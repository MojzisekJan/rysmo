import init, { import_model, export_skp, export_kmz, export_3ds, export_fbx, open_native } from './rysmo_worker.js';

// One worker owns one conversion. Terminating it cancels parsing/encoding too.
self.onmessage = async ({ data }) => {
    try {
        await init();
        if (data.kind === 'open') {
            self.postMessage({ document: open_native(data.document) });
        } else if (data.kind === 'import') {
            const document = import_model(data.name, data.bytes, data.scale, data.zUp, data.segments);
            self.postMessage({ document });
        } else if (data.kind === 'kmz') {
            const bytes = export_kmz(data.document, data.name, data.placement);
            self.postMessage({ bytes }, [bytes.buffer]);
        } else if (data.kind === 'export' || data.kind === '3ds' || data.kind === 'fbx') {
            let output;
            if (data.kind === 'fbx') output = export_fbx(data.document);
            else if (data.kind === '3ds') output = export_3ds(data.document);
            else output = export_skp(data.document, data.version);
            try {
                const bytes = output.take_bytes();
                const warnings = output.warnings();
                const packaged = output.packaged();
                self.postMessage({ bytes, warnings, packaged }, [bytes.buffer]);
            } finally {
                output.free();
            }
        } else {
            throw new Error('Unknown conversion job.');
        }
    } catch (error) {
        self.postMessage({ error: String(error) });
    }
};
