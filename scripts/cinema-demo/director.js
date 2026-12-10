// EDITOR DIRECTOR DEMO — based on the released cinema demo; regular demo unchanged.
// Run script previews this sequence. Generate script replaces it with captured shots.
// Edit the SECTION ORDER at the bottom to add, remove, or reorder scenes.
// To preview one section: set onlySection to its name; null plays the whole film.
export function sequence({ frame, caption, aspect, repeat }) {
  const onlySection = null;
  const loop = true;
  const portrait = aspect() < 0.9;

  // NAMED PARAMETERS
  // duration: transition INTO a shot, seconds (first shot snaps to its pose).
  // hold: seconds spent moving WITHIN that shot; static motion holds still.
  // yaw/pitch: radians. zoom: .25..3; SMALLER zoom moves closer.
  // pan: [horizontal, vertical] in renderer units, not mm.
  // motion: static, orbit, swirl, push-in, pull-back, pan, crane.
  // strength: 0..1, amount of the selected camera motion over hold seconds.
  // cutaway: scene peel 0..100. side/front/axial: slice offsets -.98..+.98.
  // quarter: left-front, right-front, left-back, right-back.
  // Models: position in mm; rotation in radians; scale 1 = original size.
  // open_top: skull lid 0..1. Appearance skinOpacity: .5..1 (front half only).
  // surface: model = atlas, dicom = MRI, both = blend. atlas: color regions.
  const pose = ({ position = [0,0,0], rotation = [0,0,0], scale = 1,
                  open_top = 0 } = {}) => ({ position, rotation, scale, open_top, ghost: 0 });
  const assembled = () => ({ brain: pose(), skin: pose(), skull: pose() });
  const look = {
    atlas: { surface: 'model', atlas: true, skinOpacity: .5, facets: false, light: .6 },
    mri:   { surface: 'dicom', atlas: false, skinOpacity: .5, facets: false, light: .6 },
    blend: { surface: 'both', atlas: true, skinOpacity: .5, facets: false, light: .6 },
    solid: { surface: 'model', atlas: false, skinOpacity: 1, facets: false, light: .6 },
  };

  // Movement and appearance are independent: reuse a camera with another look.
  function shot({ name, view = 'scene', duration = 4, hold = 8,
                  movement = {}, appearance = look.atlas }) {
    frame(JSON.stringify({ name, view, duration, hold,
      movement: { motion: 'orbit', strength: .55, yaw: .6, pitch: .2,
        zoom: 1.55, pan: [0,0], cutaway: 0, side: 0, front: 0,
        axial: null, quarter: 'left-front', models: assembled(), ...movement },
      appearance: { ...appearance } }));
  }
  function section({ name }, body) {
    if (onlySection !== null && onlySection !== name) return;
    caption(name);
    body();
  }

  // TRICKS: each emits real keyframes, so camera and anatomy move together.
  // Add a new trick here, then call it inside a section below.
  function reveal({ name, peel = 65, seconds = 10 }) {
    shot({ name, duration: seconds, hold: 6,
      movement: { yaw: 1.5, pitch: .4, cutaway: peel, motion: 'push-in', strength: .35 } });
  }
  function orbit({ name, view = 'brain', seconds = 14, appearance = look.atlas }) {
    shot({ name, view, hold: seconds, appearance,
      movement: { yaw: -.9, pitch: .25, zoom: 1.35, motion: 'swirl', strength: .8 } });
  }
  function sliceSweep({ name, from, to, quarter = 'left-front', appearance = look.blend }) {
    shot({ name: name + ' / enter', view: 'dicom', hold: 2, appearance,
      movement: { ...from, quarter, motion: 'orbit', strength: .15, zoom: 1.4 } });
    shot({ name: name + ' / sweep', view: 'dicom', duration: 10, hold: 4, appearance,
      movement: { ...to, quarter, yaw: 1.9, pitch: .5, zoom: 1.25,
        motion: 'crane', strength: .25 } });
  }

  // SECTION ORDER — duplicate a section({name: ...}, () => { ... }) to extend.
  section({ name: '01 / Establish the head' }, () => {
    shot({ name: 'Quiet approach', view: 'skin', appearance: look.solid, hold: 10,
      movement: { yaw: -.65, pitch: .12, zoom: 1.8, motion: 'push-in', strength: .4 } });
    shot({ name: 'Rising orbit', view: 'skin', appearance: look.solid, hold: 10,
      movement: { yaw: .3, pitch: .2, zoom: 1.5, motion: 'crane', strength: .6 } });
  });

  section({ name: '02 / Reveal the anatomy' }, () => {
    reveal({ name: 'Peel into the brain', peel: 70, seconds: 12 });
    shot({ name: 'Circle the revealed layers', hold: 12,
      movement: { yaw: 1.7, pitch: .4, cutaway: 70, motion: 'swirl', strength: .7 } });
  });

  section({ name: '03 / Explode and reassemble' }, () => {
    const spread = assembled();
    spread.skin = pose({ position: portrait ? [-45,170,-160] : [-160,0,0] });
    spread.skull = pose({ position: portrait ? [45,-170,-55] : [160,0,0], open_top: 1 });
    const lifted = { ...spread, brain: pose({ position: [0,140,0] }), skull: pose({ open_top: 1 }) };
    const seated = { ...lifted, brain: pose() };
    shot({ name: 'Front-facing exploded layers', duration: 9, hold: 8,
      movement: { models: spread, yaw: 0, pitch: .12, zoom: 2.8, motion: 'orbit', strength: .12 } });
    shot({ name: 'Lift brain above open skull', duration: 6, hold: 3,
      movement: { models: lifted, yaw: .15, zoom: 2.8, motion: 'static' } });
    shot({ name: 'Brain enters skull', duration: 7, hold: 3,
      movement: { models: seated, yaw: .3, zoom: 2.8, motion: 'static' } });
    shot({ name: 'Close skull cap', duration: 4, hold: 2,
      movement: { models: { ...seated, skull: pose() }, yaw: .3, zoom: 2.8, motion: 'static' } });
    shot({ name: 'Skin encloses the anatomy', duration: 7, hold: 8,
      movement: { yaw: .5, zoom: 1.7, motion: 'pull-back', strength: .15 } });
  });

  section({ name: '04 / Travel through MRI' }, () => {
    sliceSweep({ name: 'Sagittal passage', from: { side: -.5, axial: 0 }, to: { side: .5, axial: .2 } });
    sliceSweep({ name: 'Coronal passage', from: { front: -.45, axial: .2 }, to: { front: .45, axial: .4 }, appearance: look.mri });
    sliceSweep({ name: 'Axial descent', from: { axial: .65 }, to: { axial: -.25, side: -.2 }, appearance: look.blend });
  });

  section({ name: '05 / Four windows into the atlas' }, () => {
    ['left-front', 'right-front', 'right-back', 'left-back'].forEach((quarter, i) => {
      shot({ name: 'Atlas / ' + quarter, view: 'cutaway', duration: 6, hold: 10,
        movement: { quarter, yaw: .7 + i * 1.3, pitch: .32, zoom: 1.5,
          side: -.12, front: .12, motion: 'orbit', strength: .45 },
        appearance: i % 2 ? look.blend : look.atlas });
    });
  });

  section({ name: '06 / Surface portraits' }, () => {
    orbit({ name: 'Skin silhouette', view: 'skin', seconds: 12, appearance: look.solid });
    orbit({ name: 'Skull architecture', view: 'skull', seconds: 12, appearance: look.solid });
    orbit({ name: 'Atlas brain fly-around', view: 'brain', seconds: 16 });
  });

  section({ name: '07 / Return to the whole' }, () => {
    shot({ name: 'Reassemble and drift away', duration: 10, hold: 12,
      appearance: look.solid, movement: { yaw: -.5, pitch: .22,
        zoom: 1.4, motion: 'pull-back', strength: .6 } });
  });
  if (loop) repeat();
}
