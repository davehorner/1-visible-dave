// Store the complete host pairing, so browser guests can relay its native and
// WebSocket endpoints to other devices while this app is running.
let remembered='';
function canonical(link){
    const incoming=new URLSearchParams(new URL(link).hash.slice(1));
    const result=new URL('https://dave.thehorners.com/1-visible-dave/?music');
    const fragment=new URLSearchParams();
    for(const name of ['music','native'])if(incoming.get(name))fragment.set(name,incoming.get(name));
    if(!fragment.size)return '';
    result.hash=fragment.toString();return result.href;
}
export function rememberQrPairing(link){
    try{const value=canonical(link);if(value)remembered=value;}catch(_){}
}
export function qrBrowserLink(){
    const incoming=new URLSearchParams(location.hash.slice(1));
    if(incoming.get('music')||incoming.get('native'))return location.href;
    return remembered;
}
export function useQrBrowserPairing(link){
    rememberQrPairing(link);
    const incoming=new URLSearchParams(new URL(link).hash.slice(1)),p=new URLSearchParams(location.hash.slice(1));
    for(const name of ['music','native','wifi_ssid','wifi_security','wifi_password']){
        p.delete(name);if((name==='music'||name==='native')&&incoming.has(name))p.set(name,incoming.get(name));
    }
    history.replaceState(null,'',location.pathname+location.search+'#'+p);
}
