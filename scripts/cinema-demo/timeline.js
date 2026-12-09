// Shared by GPUI Shell and the browser.
// PARAMETER GUIDE (arguments are listed in their exact positional order)
// Commands run one after another; each timed command finishes before the next.
// seconds defaults to 0 (instant). Angles are radians, not degrees (PI = 180 deg).
//
// model(name, x, y, z, rx=0, ry=0, rz=0, scale=1, seconds=0, openTop=0, ghost=0)
//   name: "skin", "skull", or "brain".
//   x/y/z: translation in millimeters; +X right, +Y up, +Z front in scene axes.
//   rx/ry/rz: rotations around those axes, in radians, about the model center.
//   scale: 1 = original size, 0.8 = 80%; allowed range 0.1 to 4.
//   openTop: skull only; 0 = closed, 1 = fully open top (display clipping).
//   ghost: skin only; 0 = opaque, 1 = camera-facing half is 50% transparent.
//   Omitted model arguments reset to the defaults above; they do not keep old values.
//   Example: model("skull", 0,0,0, 0,0,0, 1,3,1) opens the skull over 3 seconds.
//
// camera(yaw, pitch, zoom, seconds=0)
//   yaw: orbit around the head; 0 faces the front. pitch: elevation in radians.
//   zoom: view extent, 0.25 to 3; larger numbers show more space (model looks smaller).
// sceneShot(yaw, pitch, zoom, cutaway, seconds=0)
//   Camera movement plus scene peeling: cutaway 0 = whole layers, 100 = maximum peel.
// shot(yaw, pitch, zoom, side, front, seconds=0)
//   Camera movement plus the Cutaway view's two cutting-plane offsets.
// cut(side, front, seconds=0)
//   Cutaway offsets, -0.98 to 0.98; 0,0 places the planes at the center.
// pan(x, y, seconds=0)
//   Horizontal/vertical camera offsets in renderer units (not millimeters); 0,0 centers.
// slices(sagittal, coronal, axial, seconds=0)
//   DICOM plane positions, -0.98 to 0.98; 0 = center of each axis.
// dicomShot(yaw, pitch, zoom, sagittal, coronal, axial, seconds=0)
//   Moves the camera and all three DICOM slices together over the same duration.
//
// view(name): "scene", "cutaway", "skin", "skull", "brain", "mask", or "dicom".
// surface(mode): "model", "dicom", or "both" on exposed cut surfaces.
// wait(seconds): hold the current view. caption(text): change the demo caption.
// aspect(): window width / height. repeat(): loop back to the beginning.
// Display transforms/openings/transparency do not alter downloaded model geometry.
export function sequence({ aspect, model, view, camera, shot, pan, cut, surface, wait, caption, repeat, slices, sceneShot, dicomShot }) {
    view("scene");
    model("skin",0,0,0);
    model("skull",0,0,0);
    model("brain",0,0,0);
    caption("Visible Dave - skin, skull and brain in one registered scene");
    sceneShot(1.05, 0.24, 1.55, 0, 4);
    wait(3);
    caption("Peel back the skin and skull to reveal the brain");
    sceneShot(2.1, 0.4, 1.6, 70, 10);
    caption("The layers close again as the camera returns");
    sceneShot(0.6, -0.1, 1.45, 25, 8);

    // EXPLODE: portrait stacks layers vertically; wider screens spread them sideways.
    const portrait=aspect()<0.9;
    caption("Facing forward: skin, open skull and brain");
    sceneShot(0, 0.12, 2.8, 0, 4);
    const scale=portrait?0.8:1;
    // name, x/y/z mm, rx/ry/rz radians, scale, seconds, [openTop], [ghost]
    model("brain",0,0,0,0,0,0,scale,2);
    if (portrait) {
        model("skin",-45,170,-160,0,0,0,scale,4,0,1);
        model("skull",45,-170,-55,0,0,0,scale,4,1);
    } else {
        model("skin",-160,0,0,0,0,0,scale,4,0,1);
        model("skull",160,0,0,0,0,0,scale,4,1);
    }
    wait(4);
    // ASSEMBLE: lift brain, center open skull, lower brain, close cap, restore skin.
    caption("Lifting the brain above the open skull");
    model("brain",0,140,0,0,0,0,scale,3);
    model("skull",0,0,0,0,0,0,scale,3,1);
    caption("The brain slides into the skull");
    model("brain",0,0,0,0,0,0,scale,5);
    wait(2);
    caption("Closing the skull cap");
    model("skull",0,0,0,0,0,0,scale,3,0);
    caption("The assembled brain and skull return inside the skin");
    model("skin",0,0,0,0,0,0,scale,5,0,1);
    model("brain",0,0,0,0,0,0,1,1);
    model("skull",0,0,0,0,0,0,1,1);
    model("skin",0,0,0,0,0,0,1,1,0,1);
    sceneShot(1.05, 0.24, 1.55, 25, 4);

    view("dicom");
    caption("Three linked MRI planes and the live 3D cutaway");
    surface("dicom");
    camera(1.05, 0.35, 1.2, 4);
    wait(3);
    caption("Sagittal sweep - watch the other crosshairs and the cutaway");
    // yaw, pitch, zoom, sagittal, coronal, axial, seconds
    dicomShot(0.3, 0.3, 1.2, 0.55, 0, 0, 7);
    dicomShot(0.95, 0.4, 1.2, -0.45, 0, 0, 7);
    caption("Coronal sweep through the registered MRI volume");
    dicomShot(1.6, 0.25, 1.2, 0, 0.5, 0, 7);
    dicomShot(2.3, 0.4, 1.2, 0, -0.4, 0, 7);
    caption("Axial sweep - the horizontal 3D cut follows the MRI");
    dicomShot(2.9, 0.55, 1.2, 0, 0, 0.65, 8);
    dicomShot(2.1, 0.25, 1.2, 0, 0, -0.25, 8);
    surface("both");
    caption("All three planes moving together");
    dicomShot(1.5, 0.5, 1.2, 0.3, -0.2, 0.4, 8);
    dicomShot(1.05, 0.35, 1.2, 0, 0, 0, 6);
    wait(3);

    view("skin");
    caption("The outer skin surface");
    camera(1.05, 0.24, 1.55, 4);
    wait(3);
    camera(-1.4, 0.35, 1.45, 12);

    view("skull");
    caption("Inside the head: the MRI-derived skull");
    camera(0.7, 0.2, 1.5, 5);
    wait(4);
    camera(2.6, 0.45, 1.4, 12);

    view("brain");
    caption("The detailed brain surface");
    camera(1.05, 0.24, 1.1, 5);
    wait(4);
    camera(-0.8, 0.5, 1.15, 12);
    pan(0.12, 0.06, 4);
    pan(0, 0, 4);

    view("scene");
    caption("The layers return to their shared anatomical position");
    sceneShot(1.05, 0.24, 1.55, 60, 8);
    sceneShot(0.7, 0.3, 1.5, 10, 8);
    wait(3);

    view("cutaway");
    caption("A quarter removed through skin, skull and brain");
    camera(1.05, 0.24, 1.55, 5);
    surface("model");
    wait(5);
    surface("dicom");
    caption("The original MRI on the exposed cut surfaces");
    wait(6);
    shot(0.5, 0.4, 1.4, 0.45, -0.2, 10);
    surface("both");
    caption("Anatomy and MRI together - explore deeper into the head");
    wait(5);
    shot(1.5, 0.15, 1.5, -0.35, 0.4, 10);
    cut(0, 0, 8);
    camera(1.05, 0.24, 1.55, 5);
    wait(5);

    view("scene");
    caption("Visible Dave - the journey continues");
    sceneShot(1.05, 0.24, 1.55, 0, 8);
    sceneShot(1.05, 0.24, 1.55, 25, 6);
    wait(4);
    repeat();
}
