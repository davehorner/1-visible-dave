//! Browser JavaScript adapter for the same timeline consumed by GPUI Shell.
use wasm_bindgen::prelude::*;
#[wasm_bindgen(inline_js = r#"
export async function loadCinemaDemo(source) {
    const cues = [];
    const push = cue => {
        if (cues.length >= 2048) throw new Error('Cinema scripts are limited to 2048 cues');
        cues.push(cue);
    };
    const views = {scene:['All',false],cutaway:['All',true],skin:['Skin',false],skull:['Skull',false],brain:['Tissue',false],mask:['BrainMask',false]};
    const models = {skin:'Skin',skull:'Skull',brain:'Tissue'};
    const surfaces = {model:'Model',dicom:'Dicom',both:'Both'};
    const api = Object.freeze({
        aspect:()=>window.innerWidth/Math.max(1,window.innerHeight),
        frame: optionsJson => push({Frame:JSON.parse(optionsJson)}),
        model:(name,x,y,z,rx=0,ry=0,rz=0,scale=1,seconds=0,open_top=0,ghost=0)=>{
            if(!Object.hasOwn(models,name))throw new Error('model() accepts skin, skull or brain');
            push({Model:{model:models[name],pose:{position:[x,y,z],rotation:[rx,ry,rz],scale,open_top,ghost},seconds}});
        },
        view: name => {if (name==='dicom') {push('Dicom');return;} if (!Object.hasOwn(views,name)) throw new Error('Unknown view: '+name);push({View:views[name]});},
        camera: (yaw,pitch,zoom,seconds=0) => push({Camera:{yaw,pitch,zoom,seconds}}),
        shot: (yaw,pitch,zoom,side,front,seconds=0) => push({Shot:{yaw,pitch,zoom,offset:[side,front],seconds}}),
        pan: (x,y,seconds=0) => push({Pan:{position:[x,y],seconds}}),
        cut: (side,front,seconds=0) => push({Cut:{offset:[side,front],seconds}}),
        surface: mode => {if (!Object.hasOwn(surfaces,mode)) throw new Error('Unknown surface: '+mode);push({Surface:surfaces[mode]});},
        wait: seconds => push({Wait:seconds}),
        quarterTour: (seconds=48) => push({QuarterTour:seconds}),
        repeat: () => push("Loop"),
        dicomShot: (yaw,pitch,zoom,sagittal,coronal,axial,seconds=0) => push({DicomShot:{yaw,pitch,zoom,position:[sagittal,axial,coronal],seconds}}),
        sceneShot: (yaw,pitch,zoom,cutaway,seconds=0) => push({SceneShot:{yaw,pitch,zoom,cutaway,seconds}}),
        slices: (sagittal,coronal,axial,seconds=0) => push({Slices:{position:[sagittal,axial,coronal],seconds}}),
        caption: text => {if(typeof text!=='string') throw new Error('Caption must be text');push({Caption:text});}
    });
    if (source === undefined || source === null) {
        const url = new URL('timeline.js',document.baseURI);
        url.searchParams.set('reload',Date.now());
        const response = await fetch(url);
        if (!response.ok) throw new Error('Cannot load cinema script: '+response.status);
        source = await response.text();
    }
    const url = URL.createObjectURL(new Blob([source],{type:'text/javascript'}));
    try {
        const {sequence} = await import(url);
        if (typeof sequence !== 'function') throw new Error('Export a sequence(api) function');
        await sequence(api);
        return JSON.stringify({cues,source});
    } finally { URL.revokeObjectURL(url); }

}
"#)]
extern "C" {
    #[wasm_bindgen(js_name=loadCinemaDemo)]
    fn load_demo(source: Option<String>) -> js_sys::Promise;
}
pub async fn demo(
    source: Option<String>,
) -> anyhow::Result<(brain_viewer_core::cinema::Player, String)> {
    let result = wasm_bindgen_futures::JsFuture::from(load_demo(source))
        .await
        .map_err(|e| {
            let property = |key: &str| {
                js_sys::Reflect::get(&e, &JsValue::from_str(key))
                    .ok()
                    .and_then(|v| v.as_string())
            };
            let message = property("message")
                .or_else(|| e.as_string())
                .unwrap_or_else(|| format!("{e:?}"));
            anyhow::anyhow!(
                "{}: {}",
                property("name").unwrap_or_else(|| "Script error".into()),
                message
            )
        })?;
    let envelope: serde_json::Value = serde_json::from_str(
        &result
            .as_string()
            .ok_or_else(|| anyhow::anyhow!("Invalid cinema program"))?,
    )?;
    let cues = serde_json::from_value(envelope["cues"].clone())?;
    let source = envelope["source"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("Missing script source"))?
        .to_owned();
    Ok((brain_viewer_core::cinema::Player::new(cues)?, source))
}
