// This realm owns DICOM decoding, segmentation caches and reconstruction scratch.
// Send only standalone ArrayBuffers; a WASM memory buffer cannot be transferred.
self.onmessage = async ({data}) => {
    try {
        const moduleUrl = new URL('reconstruction-worker.js', import.meta.url);
        moduleUrl.search = new URL(import.meta.url).search;
        moduleUrl.searchParams.set('protocol', '7');
        const {default: init, run_job, dicom_preview} = await import(moduleUrl.href);
        const wasm = await init({module_or_path: data.module});
        if (data.cut === -1 && !data.stl) {
            const result = dicom_preview();
            self.postMessage({result, workerBytes:wasm.memory.buffer.byteLength}, [result.slice_voxels,result.slice_dims,result.slice_transform,result.bounds]);
            return;
        }
        const result = run_job(data.model, data.threshold, data.stl, data.cut, data.preview, data.slices, data.cutaway || '');
        const transfers = data.stl ? [result] : [result.vertices, result.indices, result.geometry];
        if (data.slices && !data.stl) transfers.push(result.slice_voxels, result.slice_dims, result.slice_transform);
        self.postMessage({result, workerBytes: wasm.memory.buffer.byteLength}, transfers);
    } catch (error) {
        self.postMessage({error: String(error?.message || error)});
    }
};
