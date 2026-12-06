// This realm owns DICOM decoding, segmentation caches and reconstruction scratch.
// Send only standalone ArrayBuffers; a WASM memory buffer cannot be transferred.
self.onmessage = async ({data}) => {
    try {
        const moduleUrl = new URL('reconstruction-worker.js', import.meta.url);
        moduleUrl.search = new URL(import.meta.url).search;
        moduleUrl.searchParams.set('protocol', '2');
        const {default: init, run_job} = await import(moduleUrl.href);
        const wasmUrl = new URL('reconstruction-worker_bg.wasm', import.meta.url);
        const response = await fetch(wasmUrl, {cache: 'no-cache'});
        if (!response.ok) throw new Error(`Worker WASM download failed: ${response.status}`);
        const wasm = await init({module_or_path: response});
        const result = run_job(data.model, data.threshold, data.stl, data.cut, data.preview);
        const transfers = data.stl ? [result] : [result.vertices, result.indices, result.geometry];
        self.postMessage({result, workerBytes: wasm.memory.buffer.byteLength}, transfers);
    } catch (error) {
        self.postMessage({error: String(error?.message || error)});
    }
};
