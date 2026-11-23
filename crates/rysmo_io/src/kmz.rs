//! Self-contained KML 2.2 models with COLLADA geometry and local image resources.
//! Geographic placement maps the model origin to WGS84 coordinates. Geometry
//! uses the same visibility, materials and triangulation as COLLADA export.
use rysmo_model::Document;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AltitudeMode {
    #[default]
    RelativeToGround,
    Absolute,
    ClampToGround,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Placement {
    pub longitude: f64,
    pub latitude: f64,
    /// Metres above terrain or sea level, depending on `altitude_mode`.
    pub altitude: f64,
    /// Degrees clockwise from true north to the model's +Y axis.
    pub heading: f64,
    pub altitude_mode: AltitudeMode,
}

impl Placement {
    pub fn validate(self) -> Result<(), String> {
        if !self.longitude.is_finite() || !(-180.0..=180.0).contains(&self.longitude) {
            return Err("Longitude must be between -180 and 180 degrees.".into());
        }
        if !self.latitude.is_finite() || !(-90.0..=90.0).contains(&self.latitude) {
            return Err("Latitude must be between -90 and 90 degrees.".into());
        }
        if !self.altitude.is_finite() || !self.heading.is_finite() {
            return Err("Altitude and heading must be finite numbers.".into());
        }
        Ok(())
    }
}

fn kml(name: &str, placement: Placement) -> Result<String, String> {
    placement.validate()?;
    if name.chars().any(|c| (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{fffe}' | '\u{ffff}')) {
        return Err("Model name contains characters that XML cannot represent.".into());
    }
    let name = name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let Placement { longitude, latitude, altitude, heading, altitude_mode } = placement;
    let mode = match altitude_mode {
        AltitudeMode::RelativeToGround => "relativeToGround",
        AltitudeMode::Absolute => "absolute",
        AltitudeMode::ClampToGround => "clampToGround",
    };
    let heading = heading.rem_euclid(360.);
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <kml xmlns=\"http://www.opengis.net/kml/2.2\"><Placemark><name>{name}</name>\
         <Model><altitudeMode>{mode}</altitudeMode>\
         <Location><longitude>{longitude}</longitude><latitude>{latitude}</latitude><altitude>{altitude}</altitude></Location>\
         <Orientation><heading>{heading}</heading><tilt>0</tilt><roll>0</roll></Orientation>\
         <Scale><x>1</x><y>1</y><z>1</z></Scale>\
         <Link><href>model.dae</href></Link></Model></Placemark></kml>\n"
    ))
}

/// Export a separate interchange file without altering native project settings.
/// Placement is explicit; a default placement means longitude/latitude zero.
pub fn export(doc: &Document, name: &str, placement: Placement) -> Result<Vec<u8>, String> {
    let kml = kml(name, placement)?;
    rysmo_model::limits::validate_document(doc)?;
    let model = crate::collada::export(doc);
    let mut files = vec![("doc.kml".into(), kml.into_bytes()), ("model.dae".into(), model.dae.into_bytes())];
    files.extend(model.images);
    crate::archive::zip(&files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rysmo_math::DVec3;
    use rysmo_model::{Command, Editor, Texture};

    fn unpack(bytes: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
        let mut offset = 0;
        let mut files = std::collections::BTreeMap::new();
        while bytes[offset..].starts_with(&0x04034b50u32.to_le_bytes()) {
            let word = |at| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as usize;
            let long = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            assert_eq!(word(offset + 8), 0);
            let size = long(offset + 18);
            let name_start = offset + 30;
            let start = name_start + word(offset + 26) + word(offset + 28);
            let name = String::from_utf8(bytes[name_start..name_start + word(offset + 26)].to_vec()).unwrap();
            let data = bytes[start..start + size].to_vec();
            assert_eq!(crc32fast::hash(&data) as usize, long(offset + 14));
            assert!(files.insert(name, data).is_none());
            offset = start + size;
        }
        assert!(bytes[offset..].starts_with(&0x02014b50u32.to_le_bytes()));
        files
    }

    #[test]
    fn packages_textured_geometry_with_resolvable_local_resources_and_explicit_placement() {
        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X * 2., v: DVec3::Y, facing: None })
            .unwrap();
        let face = editor.mesh().faces().next().unwrap().0;
        let image = editor
            .apply(Command::AddImage { name: "../photo<&.png".into(), mime: "image/png".into(), data: vec![1, 2, 3] })
            .unwrap()
            .image
            .unwrap();
        let material = editor
            .apply(Command::AddMaterial {
                name: "Brick".into(),
                color: [1.; 4],
                texture: Some(Texture { image, size: [1.; 2] }),
            })
            .unwrap()
            .material;
        editor.apply(Command::Paint { faces: vec![face], material, back: false }).unwrap();
        let original = editor.doc().clone();
        let placement =
            Placement { longitude: 14.42, latitude: 50.08, altitude: 12., heading: -90., ..Default::default() };
        let files = unpack(&export(editor.doc(), "A < B & C", placement).unwrap());
        assert_eq!(files.len(), 3);
        let kml = std::str::from_utf8(&files["doc.kml"]).unwrap();
        assert!(kml.contains("A &lt; B &amp; C"));
        assert!(kml.contains("<longitude>14.42</longitude><latitude>50.08</latitude><altitude>12</altitude>"));
        assert!(kml.contains("<heading>270</heading>"));
        assert!(kml.contains("<altitudeMode>relativeToGround</altitudeMode>"));
        assert!(kml.contains("<href>model.dae</href>"));
        let dae = std::str::from_utf8(&files["model.dae"]).unwrap();
        let texture = files.keys().find(|name| name.ends_with(".png")).unwrap();
        assert!(!texture.contains('/'));
        assert_eq!(files[texture], vec![1, 2, 3]);
        assert!(dae.contains(&format!("<init_from>{texture}</init_from>")));
        assert!(dae.contains("<up_axis>Y_UP</up_axis>"));
        assert!(dae.contains("<triangles count=\"2\""));
        assert_eq!(editor.doc(), &original);
    }

    #[test]
    fn rejects_invalid_coordinates_and_xml_and_preserves_altitude_modes() {
        for placement in [
            Placement { longitude: 181., ..Default::default() },
            Placement { latitude: -91., ..Default::default() },
            Placement { longitude: f64::NAN, ..Default::default() },
            Placement { altitude: f64::INFINITY, ..Default::default() },
            Placement { heading: f64::NEG_INFINITY, ..Default::default() },
        ] {
            assert!(export(&Document::new(), "Model", placement).is_err());
        }
        assert!(export(&Document::new(), "bad\0name", Placement::default()).is_err());
        for (mode, value) in [(AltitudeMode::Absolute, "absolute"), (AltitudeMode::ClampToGround, "clampToGround")] {
            let text =
                kml("Model", Placement { altitude_mode: mode, longitude: -180., latitude: 90., ..Default::default() })
                    .unwrap();
            assert!(text.contains(&format!("<altitudeMode>{value}</altitudeMode>")));
        }
    }
}
