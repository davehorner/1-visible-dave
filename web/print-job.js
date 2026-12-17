self.onmessage = async ({data}) => {
    try {
        const {default:init, run_print_job} = await import('./print-worker.js');
        await init({module_or_path:data.module});
        const bytes=run_print_job(new Uint8Array(data.input),data.settings,data.archive);
        self.postMessage({result:bytes.buffer},[bytes.buffer]);
    } catch(error) {self.postMessage({error:String(error?.message || error)});}
};
