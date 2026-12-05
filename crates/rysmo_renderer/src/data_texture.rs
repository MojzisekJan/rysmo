//! CPU-side packing for WebGL-compatible, read-only renderer tables.
//!
//! WebGL2 has no storage buffers. A single `Rgba32Uint` texture can hold the
//! renderer's POD tables while preserving their 32-bit words for `textureLoad`.
//! Each appended table starts on a four-word (one texel) boundary.

use bytemuck::Pod;
use std::borrow::Cow;

const EMPTY_TEXEL: [u8; 16] = [0; 16];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackError {
    /// Table records must be addressable as whole 32-bit words.
    InvalidRecordSize,
    /// The packed data exceeds the u32 address space used by WGSL.
    AddressSpaceExceeded,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableRange {
    /// First 32-bit word in the packed data.
    pub word_offset: u32,
    /// Number of records in this table.
    pub len: u32,
    /// Number of 32-bit words in each record.
    pub stride_words: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataTexture {
    words: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RendererTableRanges {
    pub objects: TableRange,
    pub materials: TableRange,
    pub probes: TableRange,
    pub lights: TableRange,
    pub clusters: TableRange,
    pub light_indices: TableRange,
}

/// Reusable identity for determining whether a packed table snapshot is stale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RendererTableGeneration {
    pub scene: u64,
    pub lights: u64,
    pub probes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackedRendererTables {
    pub data: DataTexture,
    pub ranges: RendererTableRanges,
    pub(crate) generation: Option<RendererTableGeneration>,
}

impl PackedRendererTables {
    pub(crate) fn is_current(&self, generation: RendererTableGeneration) -> bool {
        self.generation == Some(generation)
    }

    pub(crate) fn new(
        objects: &[crate::scene::ObjectGpu],
        materials: &[crate::scene::MaterialGpu],
        probes: &[crate::probes::ProbeGpu],
        lights: &[crate::lights::LightGpu],
        clusters: &[[u32; 2]],
        light_indices: &[u32],
    ) -> Result<Self, PackError> {
        let mut snapshot = Self::default();
        snapshot.refresh_tables(objects, materials, probes, lights, clusters, light_indices, None)?;
        Ok(snapshot)
    }

    pub(crate) fn refresh_tables(
        &mut self,
        objects: &[crate::scene::ObjectGpu],
        materials: &[crate::scene::MaterialGpu],
        probes: &[crate::probes::ProbeGpu],
        lights: &[crate::lights::LightGpu],
        clusters: &[[u32; 2]],
        light_indices: &[u32],
        generation: Option<RendererTableGeneration>,
    ) -> Result<(), PackError> {
        self.data.clear();
        self.ranges = RendererTableRanges {
            objects: self.data.push(objects)?,
            materials: self.data.push(materials)?,
            probes: self.data.push(probes)?,
            lights: self.data.push(lights)?,
            clusters: self.data.push(clusters)?,
            light_indices: self.data.push(light_indices)?,
        };
        self.generation = generation;
        Ok(())
    }
}

impl DataTexture {
    /// Clear records without releasing storage, for repeated packed snapshots.
    pub fn clear(&mut self) {
        self.words.clear();
    }

    /// Append a GPU-compatible table, aligning it to a complete RGBA texel.
    pub fn push<T: Pod>(&mut self, records: &[T]) -> Result<TableRange, PackError> {
        let record_bytes = std::mem::size_of::<T>();
        if record_bytes < 4 || !record_bytes.is_multiple_of(4) {
            return Err(PackError::InvalidRecordSize);
        }
        let stride_words = u32::try_from(record_bytes / 4).map_err(|_| PackError::AddressSpaceExceeded)?;
        let len = u32::try_from(records.len()).map_err(|_| PackError::AddressSpaceExceeded)?;
        let aligned_len = self.words.len().checked_add(3).ok_or(PackError::AddressSpaceExceeded)? & !3;
        let record_words = records.len().checked_mul(stride_words as usize).ok_or(PackError::AddressSpaceExceeded)?;
        let end = aligned_len.checked_add(record_words).ok_or(PackError::AddressSpaceExceeded)?;
        let padded_end = end.checked_add(3).ok_or(PackError::AddressSpaceExceeded)? & !3;
        let word_offset = u32::try_from(aligned_len).map_err(|_| PackError::AddressSpaceExceeded)?;
        u32::try_from(end).map_err(|_| PackError::AddressSpaceExceeded)?;
        u32::try_from(padded_end).map_err(|_| PackError::AddressSpaceExceeded)?;
        self.words.resize(aligned_len, 0);
        let range = TableRange { word_offset, len, stride_words };
        self.words.extend_from_slice(bytemuck::cast_slice(records));
        self.words.resize(padded_end, 0);
        Ok(range)
    }

    /// Packed data, including alignment words between tables.
    pub fn words(&self) -> &[u32] {
        &self.words
    }

    /// Bytes ready for upload to `Rgba32Uint` without additional alignment or copying.
    pub fn bytes(&self) -> &[u8] {
        if self.words.is_empty() { &EMPTY_TEXEL } else { bytemuck::cast_slice(&self.words) }
    }

    /// Bytes covering the complete texture extent, zero-filling unused texels in the
    /// final row. Returns `None` when the extent cannot hold this data.
    pub fn bytes_for_extent(&self, extent: (u32, u32)) -> Option<Cow<'_, [u8]>> {
        let (width, height) = extent;
        if width == 0 || height == 0 {
            return None;
        }
        let capacity_words = u64::from(width).checked_mul(u64::from(height))?.checked_mul(4)?;
        let required_words = u64::from(self.texel_count()).checked_mul(4)?;
        if capacity_words < required_words {
            return None;
        }
        let capacity_words = usize::try_from(capacity_words).ok()?;
        if capacity_words == self.words.len() {
            return Some(Cow::Borrowed(self.bytes()));
        }
        let mut words = self.words.clone();
        words.resize(capacity_words, 0);
        Some(Cow::Owned(bytemuck::cast_slice(&words).to_vec()))
    }

    /// Number of texels needed to upload the packed words. Empty tables still need
    /// one zero texel so a backend can bind a valid, non-zero-sized texture.
    pub fn texel_count(&self) -> u32 {
        ((self.words.len() as u32) / 4).max(1)
    }

    /// A tight row-major texture extent that fits the adapter's square dimension limit.
    pub fn texture_extent(&self, max_dimension: u32) -> Option<(u32, u32)> {
        if max_dimension == 0 {
            return None;
        }
        let texels = u64::from(self.texel_count());
        let max = u64::from(max_dimension);
        if texels > max * max {
            return None;
        }
        let width = ceil_sqrt(texels).min(max).max(1);
        let height = texels.div_ceil(width);
        Some((width as u32, height as u32))
    }

    /// Address a 32-bit word in a row-major RGBA32Uint texture as `(x, y, channel)`.
    pub fn texel_address(word_offset: u32, width: u32) -> (u32, u32, u32) {
        assert!(width > 0, "texture width must be non-zero");
        let texel = word_offset / 4;
        (texel % width, texel / width, word_offset % 4)
    }
}

/// GPU allocation for a packed renderer data texture.
pub struct GpuDataTexture {
    device: wgpu::Device,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    extent: (u32, u32),
    allocation_generation: u64,
    max_dimension: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadError {
    /// The packed data exceeds the maximum square texture size supported by this device.
    ExceedsTextureLimit { texels: u32, max_dimension: u32 },
}

impl GpuDataTexture {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, max_dimension: u32) -> Result<Self, UploadError> {
        let placeholder = DataTexture::default();
        let extent = placeholder
            .texture_extent(max_dimension)
            .ok_or(UploadError::ExceedsTextureLimit { texels: placeholder.texel_count(), max_dimension })?;
        let (texture, view) = Self::allocate(device, extent);
        let mut result =
            Self { device: device.clone(), texture, view, extent, allocation_generation: 0, max_dimension };
        result.upload(queue, &placeholder)?;
        Ok(result)
    }

    fn allocate(device: &wgpu::Device, (width, height): (u32, u32)) -> (wgpu::Texture, wgpu::TextureView) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rysmo packed renderer tables"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        (texture, view)
    }

    /// Upload a complete snapshot, reallocating only when its required extent changes.
    pub fn upload(&mut self, queue: &wgpu::Queue, data: &DataTexture) -> Result<(), UploadError> {
        let extent = data.texture_extent(self.max_dimension).ok_or(UploadError::ExceedsTextureLimit {
            texels: data.texel_count(),
            max_dimension: self.max_dimension,
        })?;
        if extent != self.extent {
            (self.texture, self.view) = Self::allocate(&self.device, extent);
            self.allocation_generation = self.allocation_generation.wrapping_add(1);
        }
        let bytes = data.bytes_for_extent(extent).expect("the selected texture extent fits the packed table");
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(extent.0.checked_mul(16).expect("texture row byte size fits u32")),
                rows_per_image: Some(extent.1),
            },
            wgpu::Extent3d { width: extent.0, height: extent.1, depth_or_array_layers: 1 },
        );
        self.extent = extent;
        Ok(())
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    pub fn extent(&self) -> (u32, u32) {
        self.extent
    }

    pub fn allocation_generation(&self) -> u64 {
        self.allocation_generation
    }
}

fn ceil_sqrt(value: u64) -> u64 {
    let floor = (value as f64).sqrt() as u64;
    if floor * floor == value { floor } else { floor + 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn tables_start_on_texel_boundaries_and_keep_record_strides() {
        let mut packed = DataTexture::default();
        let objects = packed.push(&[[1_u32, 2, 3, 4], [5, 6, 7, 8]]).unwrap();
        let clusters = packed.push(&[[9_u32, 10], [11, 12]]).unwrap();
        let materials = packed.push(&[[13_u32; 28]]).unwrap();

        assert_eq!(objects, TableRange { word_offset: 0, len: 2, stride_words: 4 });
        assert_eq!(clusters, TableRange { word_offset: 8, len: 2, stride_words: 2 });
        assert_eq!(materials, TableRange { word_offset: 12, len: 1, stride_words: 28 });
        assert_eq!(packed.words()[8..12], [9, 10, 11, 12]);
        assert_eq!(packed.words()[12..], [13; 28]);
        assert_eq!(packed.texel_count(), 10);
        assert_eq!(packed.bytes().len(), 10 * 16);
        assert_eq!(packed.bytes_for_extent((4, 3)).unwrap().len(), 12 * 16);
    }

    #[test]
    fn empty_tables_and_texture_addresses_are_valid() {
        let mut packed = DataTexture::default();
        let empty = packed.push::<[u32; 4]>(&[]).unwrap();
        assert_eq!(empty, TableRange { word_offset: 0, len: 0, stride_words: 4 });
        assert_eq!(packed.texel_count(), 1);
        assert_eq!(packed.bytes(), &[0; 16]);
        assert_eq!(packed.texture_extent(2048), Some((1, 1)));
        assert_eq!(packed.texture_extent(0), None);
        assert_eq!(DataTexture::texel_address(0, 8), (0, 0, 0));
        assert_eq!(DataTexture::texel_address(7, 8), (1, 0, 3));
        assert_eq!(DataTexture::texel_address(32, 8), (0, 1, 0));
    }

    #[test]
    fn texture_extent_rejects_tables_larger_than_the_adapter_limit() {
        let mut packed = DataTexture::default();
        packed.push(&[[0_u32; 4]; 5]).unwrap();
        assert_eq!(packed.texture_extent(2), None);
        assert_eq!(packed.texture_extent(3), Some((3, 2)));
        let bytes = packed.bytes_for_extent((3, 2)).unwrap();
        assert_eq!(bytes.len(), 6 * 16);
        assert_eq!(&bytes[5 * 16..], &[0; 16]);
        assert!(packed.bytes_for_extent((2, 2)).is_none());
    }

    #[test]
    fn table_ranges_cannot_exceed_the_wgsl_u32_address_space() {
        let mut packed = DataTexture::default();
        assert_eq!(packed.push(&[[0_u8; 3]]), Err(PackError::InvalidRecordSize));
    }

    #[test]
    fn renderer_object_material_and_light_records_have_shader_word_strides() {
        let mut packed = DataTexture::default();
        let objects = packed.push(&[crate::scene::ObjectGpu::default()]).unwrap();
        let materials = packed.push(&[crate::scene::MaterialGpu::default()]).unwrap();
        let lights = packed.push(&[crate::lights::LightGpu::default()]).unwrap();
        assert_eq!(objects.stride_words, 4);
        assert_eq!(materials.stride_words, 28);
        assert_eq!(lights.stride_words, 16);
        assert_eq!(materials.word_offset, 4);
        assert_eq!(lights.word_offset, 32);
    }

    #[test]
    fn renderer_snapshot_contains_six_aligned_tables_in_shader_order() {
        let snapshot = PackedRendererTables::new(
            &[crate::scene::ObjectGpu::default()],
            &[crate::scene::MaterialGpu::default()],
            &[crate::probes::ProbeGpu::zeroed()],
            &[crate::lights::LightGpu::default()],
            &[[3, 1]],
            &[7, 9],
        )
        .unwrap();
        assert_eq!(snapshot.ranges.objects.stride_words, 4);
        assert_eq!(snapshot.ranges.materials.stride_words, 28);
        assert_eq!(snapshot.ranges.probes.stride_words, 48);
        assert_eq!(snapshot.ranges.lights.stride_words, 16);
        assert_eq!(snapshot.ranges.clusters.stride_words, 2);
        assert_eq!(snapshot.ranges.light_indices.stride_words, 1);
        for range in [
            snapshot.ranges.objects,
            snapshot.ranges.materials,
            snapshot.ranges.probes,
            snapshot.ranges.lights,
            snapshot.ranges.clusters,
            snapshot.ranges.light_indices,
        ] {
            assert_eq!(range.word_offset % 4, 0);
        }
    }

    #[test]
    fn renderer_table_generation_changes_only_when_any_table_changes() {
        let initial = RendererTableGeneration::default();
        assert_eq!(initial, RendererTableGeneration { scene: 0, lights: 0, probes: 0 });
        assert_ne!(initial, RendererTableGeneration { scene: 1, lights: 0, probes: 0 });
        assert_ne!(initial, RendererTableGeneration { scene: 0, lights: 1, probes: 0 });
        assert_ne!(initial, RendererTableGeneration { scene: 0, lights: 0, probes: 1 });
    }

    #[test]
    fn refresh_reuses_packed_capacity_and_records_generation() {
        let generation = RendererTableGeneration { scene: 3, lights: 2, probes: 1 };
        let mut snapshot = PackedRendererTables::default();
        assert!(!snapshot.is_current(generation));
        snapshot
            .refresh_tables(
                &[crate::scene::ObjectGpu::default()],
                &[crate::scene::MaterialGpu::default()],
                &[crate::probes::ProbeGpu::zeroed()],
                &[crate::lights::LightGpu::default()],
                &[[3, 1]],
                &[7, 9],
                Some(generation),
            )
            .unwrap();
        let capacity = snapshot.data.words.capacity();
        assert!(snapshot.is_current(generation));
        assert_eq!(snapshot.ranges.objects.len, 1);
        assert_eq!(snapshot.ranges.light_indices.len, 2);

        snapshot
            .refresh_tables(
                &[crate::scene::ObjectGpu::default()],
                &[crate::scene::MaterialGpu::default()],
                &[crate::probes::ProbeGpu::zeroed()],
                &[crate::lights::LightGpu::default()],
                &[[3, 1]],
                &[7, 9],
                Some(generation),
            )
            .unwrap();
        assert!(snapshot.data.words.capacity() >= capacity);
        assert!(snapshot.is_current(generation));
        assert!(!snapshot.is_current(RendererTableGeneration { scene: 4, ..generation }));
    }

    #[test]
    fn gpu_texture_uploads_snapshots_and_reallocates_on_extent_change() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("a GPU/software adapter is required for this renderer test");
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let mut gpu = GpuDataTexture::new(&device, &queue, device.limits().max_texture_dimension_2d).unwrap();
        assert_eq!(gpu.extent(), (1, 1));

        let mut packed = DataTexture::default();
        packed.push(&[[1_u32, 2, 3, 4]]).unwrap();
        gpu.upload(&queue, &packed).unwrap();
        assert_eq!(gpu.extent(), (1, 1));

        let mut larger = DataTexture::default();
        larger.push(&[[5_u32, 6, 7, 8]; 5]).unwrap();
        gpu.upload(&queue, &larger).unwrap();
        assert_eq!(gpu.extent(), (3, 2));
    }
}
