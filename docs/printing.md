# Print-bed preparation

Open `?printer` or run `visible-dave --printer` to start with the CHARM eyes on the bed.
Chamber 05's **Printer** button starts with the current label, or the three primary
layers when **Compare** is active. The CHARM tab offers all 54 native labels and
the separate subcutaneous fat estimate. **All native** skips that estimate because
the complete Fat label includes it. Use **Separate** to print both fat options.

Select labels by name or ID, assign heads, and choose **Apply & arrange**.
**Together** retains the registered positions. **Separate** packs each label independently.

For a CHARM-only assembly in **Together**, choose one cut or leave both unchecked.
**Split in half** separates left and right near the midpoint of the eyes.
**Split at cranium** makes a horizontal cap about 5 mm above the tops of the eyes
at full scale. Both cuts use the eye landmarks even if Eyes is unselected.
Choose layers that extend to both sides of the plane. Each side keeps its tissue
positions and print heads, with the cut face initially on the bed.

**3MF plate** saves the selected plate. **Export set** includes individual part STLs,
plate STLs, 3MF plates and a manifest. Review thin walls and disconnected islands
in a slicer before printing. Small MRI labels may be below nozzle resolution.

In the Scan chamber on desktop, web, or Android, choose **Printer** to capture the current fracture
pattern, skull halves, brain, and any active slice cut. The demo pauses while you
prepare the print set. Returning to the chamber preserves that inspection state.

Choose **Bambu Lab H3C** to fill a 330 × 320 × 325 mm build volume. Dimensions
remain editable for custom beds. **Bambu Lab H2D · dual nozzle** uses the
300 × 320 × 325 mm shared printable volume; **H2D · single nozzle** uses
325 × 320 × 325 mm. Selecting a preset updates the dimensions and rearranges
the current parts. These limits follow [Bambu’s H2D specifications](https://cdn1.bambulab.com/documentation/h2d/en/H2D_Laser_Full_Combo_20250305.pdf).
Choose the matching H2D nozzle profile and check placement in Bambu Studio:
the two nozzle areas are offset, and the combined 350 mm width is not a
shared printable area for a dual-material part.

Set bed width, depth, and height in millimeters; skin wall thickness; scale;
part spacing; edge margin; and nozzle diameter, then choose **Apply & arrange**.
Skin wall thickness is the requested final thickness, even when scaling anatomy.
The offset shell closes each shard's edges. Anatomical slice cuts and split
models receive caps, including holes in their cross-sections. Skull and brain
cuts rebuild capped intersections from the MRI scalar field at the current
preview resolution, preserving porous bone without open mesh-cut boundaries.

Toggle skin, skull, and brain groups, optionally split the brain, or exclude
individual parts. Select a part in the list or bed preview to rotate it about
X, Y, or Z. **Auto orient** selects a lower profile before manual rotations.
Packing can rotate parts within the bed and creates additional plates as needed.
Use the **View** menu beside the plate controls to choose **Layout**, **3D**, or
**Both** for the current plate. Each plate remembers its own choice. Layout shows
footprint bounds from above; 3D shows the printable meshes at their arranged
positions, colored by assigned head. Selected parts are highlighted in orange.
Drag the 3D view to orbit, use the wheel or a two-finger pinch to zoom, or choose **Reset 3D**.
On narrow screens **Both** stacks the views; **Settings** opens the bed and part controls and **Preview** returns to the plate.
The part list follows the current plate. Parts exceeding the usable bed
or height trigger automatic fitting: the entire print set uses one smaller uniform
scale, preserving proportions and mating surfaces. Skin walls are regenerated at
the requested thickness. The part list and manifest record the actual scale.
Export remains blocked if the requested wall itself cannot fit the bed.

The printer supports **head assignments 1–9**. Select a part, then its head.
Defaults are skin on head 1, skull on head 2, and brain on head 3. These are
editable assignments, not assumptions about installed material. Nozzle diameter
is currently shared by the preparation settings.

**Export…** asks for a destination folder on desktop. Web downloads a ZIP;
Android opens the system Save dialog for the ZIP. ZIPs use lossless compression;
plate assembly processes one plate at a time to limit memory. Web prepares the
geometry and ZIP in a separate worker so controls remain responsive. Each full export contains:

- `plate-XX.3mf`: unsliced plate with named parts, requested extruder numbers,
  nine material slots, units, colors, assembly components and placement.
- `plate-XX-mm.stl`: each complete plate, with separate shells in arranged positions.
- `parts/head-XX-NAME-mm.stl`: individual parts with their assigned head in the filename.
- `manifest.json`: units, bed settings, wall thickness, fracture seed, head assignments,
  part dimensions and placement, and mesh warnings.
- `README.txt`: import and validation notes.

**3MF plate…** exports the current plate directly: desktop asks for a `.3mf`
file, web downloads it, and Android opens the system Save dialog with a 3MF MIME
type. **Export set…** retains the full folder/ZIP workflow with both formats.

Open 3MF in Bambu Studio, select the installed printer/nozzle profile, and map
its nine requested filament slots to the actual tools and loaded materials.
The file contains geometry and placement, not sliced G-code or calibrated
machine/filament profiles. Supports, infill, adhesion and tool clearance still
need slicer configuration. Bambu Studio import is not yet visually verified on
this development machine.

Import STL at millimeter scale and preserve placement. **STL cannot encode print-head
assignments**; apply the numbered assignments in the slicer using its actual printer
profile. This is geometry preparation, not machine-specific G-code or a calibrated
slicer project. Supports, infill, adhesion and tool clearance are configured there.

Skin shards are reconstructed as closed volumes with the requested wall thickness,
including closed fracture sides and slice caps. Remeshing uses a grid spacing of
0.6 mm or finer (at most one third of the wall thickness), so fine surface details
can soften. Disconnected pieces are laid out separately and sub-nozzle specks are
removed automatically. The manifest records this preparation.

Skin export requires closed edges, consistent winding, connected vertex fans and
positive volume after micrometer coordinate welding. A failed check blocks export;
validated skin shards do not require slicer mesh repair. Supports, infill and adhesion
still need normal slicer configuration. Other anatomical parts retain edge warnings
and may contain thin original features. The MRI skull segmentation remains unvalidated.

## Selected atlas regions

From **Tour**, choose **Print atlas…**. The current structure or combined tour
selection opens directly in Printer, with the H3C dimensions and anatomy groups
disabled. The same **Atlas regions** picker is available in Scan → Printer.
Search names and toggle individual regions. **Clear** resets the selection;
**Atlas only** disables the skin, skull and whole-brain groups. Click a region's
H1–H9 button to cycle its requested tool, then **Apply & arrange**. Unapplied
selection or tool changes disable export.

- **Together** keeps the selected regions in their registered physical positions
  as one multipart assembly. Scaling, rotation and bed placement apply to the
  assembly as a whole. Regions retain their own names and tool assignments in
  3MF; this mode does not boolean-fuse neighboring regions into a single solid.
- **Separate** normalizes and arranges each region independently across plates.
  Parts can be rotated, excluded and assigned tools individually. It does not
  add assembly connectors or mating clearances.

Atlas marching-cubes winding is corrected for positive volume. Each region is
checked for finite geometry, closed oriented edges and connected vertex fans;
invalid geometry blocks atlas preparation/3MF export with the region's name.
All 147 embedded named regions pass the preparation validation. The original
atlas has small structures and fine features that can be below a nozzle's useful
resolution even when the mesh is closed. More than nine regions reuse requested
tools by default; they do not require more than nine printer heads.

3D preview colors show the requested tool palette. Selection highlights an
assembly or part. The manifest also records the atlas region IDs, names, original
atlas colors, triangle ranges and requested heads.

Validation commands:

```powershell
cargo test --locked -p brain-viewer --lib atlas_print
node scripts/test-print-worker.mjs inspection/scan-web
python scripts/test-print-3mf.py inspection/h3c-worker/together.3mf inspection/h3c-worker/separate.3mf
```

The WASM test exercises preparation, direct 3MF and full ZIP output from the
actual built worker. The Python check parses the package/XML independently,
checks object references/transforms and tool ranges, and validates every mesh's
oriented closed edges and positive volume.
