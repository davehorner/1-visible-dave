"""Validate generated 3MF package structure, material mapping and closed meshes."""
import collections
import json
import math
from pathlib import Path
import sys
import xml.etree.ElementTree as ET
import zipfile

ns = {"m": "http://schemas.microsoft.com/3dmanufacturing/core/2015/02"}
for filename in sys.argv[1:]:
    with zipfile.ZipFile(filename) as package:
        assert package.testzip() is None
        ET.fromstring(package.read("[Content_Types].xml"))
        ET.fromstring(package.read("_rels/.rels"))
        model = ET.fromstring(package.read("3D/3dmodel.model"))
        config = ET.fromstring(package.read("Metadata/model_settings.config"))
        project = json.loads(package.read("Metadata/project_settings.config"))
    assert model.get("unit") == "millimeter"
    assert len(project["filament_colour"]) == 9
    objects = {o.get("id"): o for o in model.findall("m:resources/m:object", ns)}
    assert objects
    meshes = 0
    for obj in objects.values():
        mesh = obj.find("m:mesh", ns)
        for component in obj.findall("m:components/m:component", ns):
            assert component.get("objectid") in objects
        if mesh is None:
            continue
        meshes += 1
        points = [tuple(float(v.get(axis)) for axis in "xyz") for v in mesh.findall("m:vertices/m:vertex", ns)]
        assert all(math.isfinite(v) for point in points for v in point)
        edges = collections.Counter()
        volume = 0.0
        for face in mesh.findall("m:triangles/m:triangle", ns):
            ids = [int(face.get(f"v{i}")) for i in (1, 2, 3)]
            assert len(set(ids)) == 3 and all(0 <= i < len(points) for i in ids)
            a, b, c = (points[i] for i in ids)
            volume += (a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6
            for i, j in zip(ids, ids[1:]+ids[:1]):
                edges[(i, j)] += 1
        assert volume > 0
        assert all(n == 1 and edges[(j, i)] == 1 for (i, j), n in edges.items())
    items = model.findall("m:build/m:item", ns)
    assert items and all(item.get("objectid") in objects for item in items)
    for item in items:
        matrix = list(map(float, item.get("transform").split()))
        assert len(matrix) == 12 and all(math.isfinite(v) for v in matrix)
    heads = [int(m.get("value")) for m in config.findall(".//metadata") if m.get("key") == "extruder"]
    assert heads and all(1 <= h <= 9 for h in heads)
    print(f"{Path(filename).name}: {len(items)} build objects, {meshes} closed meshes, tools {sorted(set(heads))}")
