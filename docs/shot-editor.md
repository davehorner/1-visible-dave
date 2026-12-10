# Docked shot editor

Open `?editor` on the web or launch desktop with `--editor`. The authoring
workspace is separate from the regular views. On its first visit, it starts
**Preview all** for the saved project. An empty project loads and plays the
director demo instead. Returning to the editor preserves playback rather than
restarting it. The editor does not preload every anatomy view.

The script chooses the initial model instead of reconstructing a full scene
before playback. The director opening uses skin; the full scene is prepared
one view ahead while the skin animates. Mesh reconstruction uses background
executor threads on native platforms and a Web Worker in the browser. Preparation
does not mark the displayed model busy or stop its animation.

The editor's top actions and preview view selector use GPUI Kit TabBars, with
horizontal scrolling and overflow menus instead of wrapping. Normal desktop
launches start the demo; `--editor` opens this workspace directly.

The workspace uses GPUI Kit's dock area, panel chrome and split layout. Drag a
panel title to move it, drag dividers to resize, or use the panel's zoom control.
Wide windows start with Sections & Keyframes on the left, Preview and Generated
Script in the center, and Shot Properties on the right. Narrow windows put the
editing panels in tabs beneath the preview.
Short landscape windows put all four panels in a full-height tab group, so the
preview does not shrink to a strip. Changing between wide, narrow and short
layouts resets the panel arrangement to that responsive default; captured data
and script text stay intact.

## Capture and preview

Sections and keyframes use GPUI Kit's tree. During playback the current section
and keyframe are highlighted, collapsed ancestors open, and the current keyframe
scrolls into view when it changes. The property fields follow the same keyframe.
Pause keeps the current selection; replay and looping start tracking from the
first keyframe again. Section-only previews track their original section.

Click a section or keyframe in the tree to reveal and select its named options
in the script editor. Helper-generated shots jump to the generating call; if a
shot is entirely dynamic, navigation falls back to its section. The script pane
opens automatically when it is behind another dock tab. **Follow: on** scrolls
and selects the playing keyframe in the script without taking keyboard focus or
switching dock tabs. Turn it off to read or edit without playback moving the
selection. Tree clicks still navigate while follow is off.

**Back to app** returns to the regular viewer; **Editor** in the app navigation
returns to the workspace. Switching preserves the script, keyframes, dock, and
current playback. Web URLs track the selected workspace.

1. Choose Scene, Cutaway, DICOM, Skin, Skull or Brain inside Preview.
2. Frame the camera using the mouse/touch controls. In Cutaway, choose a quarter
   and drag the slices; switch the primary drag tool to rotate if desired.
3. Set the shot name, transition duration and shot length in Shot Properties.
   Choose Orbit, Swirl, Push in, Pull back, Pan, Crane, or Static under Movement.
   Strength controls the size of the move. Choosing a preset previews it; Preview
   camera motion replays the move without adding a keyframe.
4. **Add keyframe** captures the current state, appends it to the selected
   section, and regenerates the script.
5. Change the view or camera, then capture another keyframe.
6. **Preview all** starts at the first captured shot; **Preview section** plays
   only the selected section. Pause/Resume, Replay and Stop control playback.
   Interacting with the preview pauses playback.

The first keyframe establishes the starting state immediately. Each subsequent
keyframe's duration controls the transition *from the previous shot*. Shot length
(`hold` in the script) is the screen time at the destination: the chosen camera
direction moves throughout that time, or stays still with Static. Loading consumes no animation
time. View changes load the required geometry before advancing.

New captures default to an eight-second Orbit. **Apply camera direction to
section** gives every shot in the selected section the chosen preset, strength
and shot length, retaining their framing, slices and appearance. This also gives
older static captures visible camera motion even if their angles are identical.

Select a captured keyframe to recall it and edit its properties. **Apply names &
timing** updates its name, duration and hold, and renames the selected section.
**Update selected movement** captures only the current camera, cuts and model
poses. **Update selected appearance** captures only the current look. Neither
operation overwrites the other half. Up/down reorders keyframes within a section;
Delete removes the selected keyframe. Add section creates a separately named group.

## Named script parameters

Generate script rebuilds the script from captured keyframes. Copy script copies
the editor's current text, including manual edits. Run script executes that text
in the browser's JavaScript adapter or desktop GPUI Shell (with `scripting`
enabled). On Android native, captured projects preview through the Rust player;
the app does not embed a JavaScript engine for arbitrary script execution.

Generated scripts export `sequence(api)` and define two small helpers:

```js
export function sequence({ frame, caption }) {
    const keyframe = options => frame(JSON.stringify(options));
    const section = ({ name }, body) => { caption(name); body(); };
    // section({ name: "MRI overview" }, () => {
    //     keyframe({ name, view, duration, hold, movement, appearance });
    // });
}
```

`frame` is the validated host bridge; users edit the named `keyframe` options.
Sections are named JavaScript groups with a caption and their own preview in the
authoring workspace. Existing positional script commands continue to work.

| Parameter | Meaning |
| --- | --- |
| `name` | Shot label |
| `view` | `scene`, `cutaway`, `dicom`, `skin`, `skull`, or `brain` |
| `duration`, `hold` | Transition and on-screen shot length in seconds, 0–600; duration is ignored for the first shot |
| `movement.motion` | `static`, `orbit`, `swirl`, `push-in`, `pull-back`, `pan`, or `crane` |
| `movement.strength` | Motion intensity, 0–1; default 0.55 |
| `movement.yaw`, `pitch` | Camera angles in radians; pitch -1.56…1.56 |
| `movement.zoom` | Orthographic camera scale, 0.25–3; captures resolve auto-fit to the displayed framing |
| `movement.pan` | `[horizontal, vertical]` in renderer coordinates (100 mm per unit) |
| `movement.cutaway` | Scene peeling percentage, 0–100 |
| `movement.side`, `front`, `axial` | Normalized slice offsets, -0.98…0.98; axial is used in DICOM |
| `movement.quarter` | `left-front`, `left-back`, `right-front`, or `right-back` |
| `movement.models` | Named `brain`, `skin`, `skull` pose objects |
| Pose `position`, `rotation`, `scale` | XYZ translation in mm, XYZ Euler rotation in radians, and scale |
| Pose `open_top`, `ghost` | Skull opening and skin ghosting fractions; skin opacity is controlled by appearance |
| `appearance.surface` | `model`, `dicom`, or `both` for exposed cut faces |
| `appearance.atlas` | Enable registered atlas colors |
| `appearance.skinOpacity` | Camera-facing skin opacity, 0.5–1; the opposite half stays opaque |
| `appearance.facets`, `light` | Faceted shading and light angle in radians |

Camera, slice and model motion use smooth easing. Camera yaw follows the short
rotation across ±π. Changing quarters closes the old cut before opening the new
one. Discrete surface/color choices switch halfway through the transition;
skin opacity interpolates continuously. Cross-view transitions establish the
destination view before moving its camera rather than morphing one mesh type
into another. Preview and generated scripts use the same Rust cue player.
Directed camera moves have eased starts and finishes. Orbit arcs around the
captured framing; Swirl adds vertical movement and a subtle zoom; Push in/Pull
back change magnification; Pan travels horizontally; Crane moves vertically
with a tilt. These moves do not alter source geometry or printable dimensions.

## Keeping a project

Captures, timing edits, ordering and section changes autosave a draft to browser
local storage or the native user-data directory (`VisibleDave/storyboard-v1.json`).
Private browsing or denied storage can prevent persistence; the status text
reports a save failure. **Copy project JSON** produces an editable project backup;
**Paste project** restores and validates one. Script text is an export, not the
editable project format. Manual text edits are not autosaved into the project and
Generate script replaces them, so copy edited scripts before regenerating.

The editor and projects retain atlas-estimate and source-orientation limitations
documented in the [atlas pipeline](atlas-pipeline.md).

## Director demo script

The editor opens with a separate director demo based on the released cinema script. **Director demo** loads and runs this example; **Generate script** writes your captured keyframes instead. Running a script made of named sections and keyframes replaces the Sections & Keyframes list and saves that project, so the list matches the script. Legacy positional scripts still play but cannot be imported as captured keyframes. Neither changes the regular demo or other views.

Edit `onlySection` near the top to preview one named section, or leave it `null` for the whole film. Set `loop` to `false` for a single pass. The section order is at the bottom: duplicate a `section({ name: ... }, () => { ... })` block to add a scene. Reusable `reveal`, `orbit`, and `sliceSweep` tricks use named options. The parameter guide in the script describes units, timing, camera direction, layer transforms, and appearance. Click **Run script** to preview your edits; **Copy script** saves them to the clipboard. Script text is separate from the captured project and is not autosaved.

