#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy==2.4.6", "pillow==12.2.0", "fast-simplification==0.1.13"]
# ///
"""Bake lightweight display meshes from the local Modern Level 1 asset exports."""
import argparse
from io import BytesIO
import json
from pathlib import Path
import struct

import fast_simplification
import numpy as np
from PIL import Image


# Use the existing Modern meshes. Exclude the original game's caches and layout.
ASSETS = (
    ("world/nature.glb", "nature_rock", "rock", 230),
    ("world/nature.glb", "nature_fern", "fern", 180),
    ("world/nature.glb", "nature_shrub", "shrub", 210),
    ("world/authored-tree.glb", "tree_branches", "tree", 270),
    ("world/authored-tree.glb", "tree_leaves", "tree", 460),
    ("world/authored-tree.glb", "tree_trunk", "tree", 280),
    ("world/spell-jar.glb", None, "jar", 125),
    ("characters/Goat.glb", None, "goat", 1160),
)

COMPONENT = {5121: np.dtype("u1"), 5123: np.dtype("<u2"), 5125: np.dtype("<u4"), 5126: np.dtype("<f4")}
ELEMENTS = {"SCALAR": 1, "VEC2": 2, "VEC3": 3}


class Glb:
    def __init__(self, path):
        payload = path.read_bytes()
        magic, version, size, json_length, json_tag = struct.unpack_from("<4sIIII", payload)
        if (magic, version, size, json_tag) != (b"glTF", 2, len(payload), 0x4E4F534A):
            raise ValueError(f"Expected local glTF 2.0 binary: {path}")
        self.doc = json.loads(payload[20:20 + json_length])
        self.binary = memoryview(payload)[28 + json_length:]

    def view(self, index):
        view = self.doc["bufferViews"][index]
        start = view.get("byteOffset", 0)
        return self.binary[start:start + view["byteLength"]]

    def accessor(self, index):
        accessor = self.doc["accessors"][index]
        components = ELEMENTS[accessor["type"]]
        dtype = COMPONENT[accessor["componentType"]]
        view = accessor["bufferView"]
        stride = self.doc["bufferViews"][view].get("byteStride", dtype.itemsize * components)
        return np.ndarray((accessor["count"], components), dtype, self.view(view),
                          accessor.get("byteOffset", 0), (stride, dtype.itemsize))

    def image(self, texture):
        source = self.doc["textures"][texture]["source"]
        view = self.doc["images"][source]["bufferView"]
        with Image.open(BytesIO(self.view(view))) as image:
            return np.asarray(image.convert("RGBA")) / 255


def sample(texture, uv):
    h, w, _ = texture.shape
    column = (uv[..., 0] * w).astype(np.int64) % w
    row = (uv[..., 1] * h).astype(np.int64) % h
    return texture[row, column]


def linear(srgb):
    return np.where(srgb <= .04045, srgb / 12.92, ((srgb + .055) / 1.055) ** 2.4)


def foliage(vertices, faces, visible_colors, target):
    """Replace the source's isolated alpha cards with opaque leaf clusters in the same canopy."""
    centers = vertices[faces].mean(axis=1)
    bin_size = .32
    while True:
        _, groups, counts = np.unique(np.floor(centers / bin_size), axis=0, return_inverse=True, return_counts=True)
        if len(counts) <= target // 4:
            break
        bin_size *= 1.16
    origin = np.zeros((len(counts), 3))
    color = np.zeros_like(origin)
    np.add.at(origin, groups, centers)
    np.add.at(color, groups, visible_colors)
    origin /= counts[:, None]
    color /= counts[:, None]
    # Two angled leaf clusters preserve both side-on and top views of the canopy.
    rng = np.random.default_rng(1104)
    theta = rng.uniform(0, np.pi * 2, len(counts))
    span = np.minimum(bin_size * .88, .13 + np.sqrt(counts) * .056)
    right = np.array([np.cos(theta), theta * 0, np.sin(theta)]).T * span[:, None]
    along = np.array([-np.sin(theta), theta * 0, np.cos(theta)]).T * span[:, None]
    up = np.array([theta * 0, span, theta * 0]).T
    patches = np.stack((origin - right, origin + up * .52 + along * .2, origin + right,
                        origin - up * .41, origin - along, origin + up * .31 + right * .34,
                        origin + along, origin - up * .48 - right * .14), axis=1)
    pattern = np.array([[0, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]])
    mesh = patches.reshape((-1, 3))
    triangles = (8 * np.arange(len(counts))[:, None, None] + pattern[None]).reshape((-1, 3))
    tones = np.array([.74, 1.15, .95, .80, .83, 1.04, .92, .78])
    palette = (color[:, None] * tones[None, :, None]).reshape((-1, 3))
    return mesh, triangles, palette, None, True


def bake(glb, primitive, target, leaf_canopy):
    attributes = primitive["attributes"]
    vertices = glb.accessor(attributes["POSITION"]).copy()
    normals = glb.accessor(attributes["NORMAL"]).copy()
    faces = glb.accessor(primitive["indices"]).reshape((-1, 3)).astype(np.int32)
    material = glb.doc["materials"][primitive["material"]]
    pbr = material["pbrMetallicRoughness"]
    tint = np.array(pbr.get("baseColorFactor", [1, 1, 1, 1]))[:3]
    texture = glb.image(pbr["baseColorTexture"]["index"]) if "baseColorTexture" in pbr else None
    cutout = material.get("alphaMode") in ("MASK", "BLEND")
    if texture is None:
        colors = np.broadcast_to(tint, vertices.shape)
    else:
        uv = glb.accessor(attributes["TEXCOORD_0"])
        rgba = sample(texture, uv)
        colors = linear(rgba[:, :3]) * tint
        if cutout:
            # Retain the actual leaves and discard the unused parts of their cards.
            uv_tri = uv[faces]
            middle = uv_tri.mean(axis=1)
            probes = np.concatenate((middle[:, None], (uv_tri + middle[:, None]) * .5), axis=1)
            coverage = sample(texture, probes)
            weights = coverage[..., 3]
            keep = weights.max(axis=1) >= .24
            count = np.zeros(len(vertices))
            baked = np.zeros(vertices.shape)
            face_colors = (linear(coverage[..., :3]) * weights[..., None]).sum(axis=1)
            face_colors /= np.maximum(.01, weights.sum(axis=1))[:, None]
            if leaf_canopy:
                return foliage(vertices, faces[keep], face_colors[keep], target)
            for column in faces[keep].T:
                np.add.at(count, column, 1)
                np.add.at(baked, column, face_colors[keep])
            used = count > 0
            colors[used] = baked[used] / count[used, None] * tint
            faces = faces[keep]

    if len(faces) > target:
        used = np.unique(faces)
        source, colors, normals = vertices[used], colors[used], normals[used]
        # Weld coincident positions for the closed goat and rock surfaces so UV seams do not open up.
        if not cutout:
            _, first, mapping = np.unique(vertices.round(5), axis=0, return_index=True, return_inverse=True)
            vertices, faces = vertices[first], mapping[faces].astype(np.int32)
        vertices, faces = fast_simplification.simplify(vertices, faces, target_count=target)
        # Reproject local shading and albedo in bounded batches. Blending a few source
        # samples keeps isolated texture speckles from taking over a decimated triangle.
        projected_colors, projected_normals = [], []
        for start in range(0, len(vertices), 48):
            offsets = vertices[start:start + 48, None, :] - source
            distance = np.einsum("ijk,ijk->ij", offsets, offsets)
            local = np.argpartition(distance, 3, axis=1)[:, :4]
            weights = 1 / (np.take_along_axis(distance, local, axis=1) + .00016)
            weights /= weights.sum(axis=1)[:, None]
            projected_colors.append(np.einsum("ij,ijk->ik", weights, colors[local]))
            projected_normals.append(np.einsum("ij,ijk->ik", weights, normals[local]))
        colors, normals = np.concatenate(projected_colors), np.concatenate(projected_normals)
    return vertices, faces, colors, None if cutout else normals, bool(material.get("doubleSided") or cutout)



class AssetPack:
    def __init__(self):
        self.binary = bytearray()
        self.doc = {"asset": {"version": "2.0", "generator": "MagicCarpet gatehouse art exporter"},
                    "scene": 0, "scenes": [{"nodes": []}], "nodes": [], "meshes": [],
                    "materials": [{"doubleSided": double, "pbrMetallicRoughness": {"roughnessFactor": .89,
                                   "metallicFactor": 0}} for double in (False, True)],
                    "bufferViews": [], "accessors": []}
        self.groups = {}

    def accessor(self, data, component, kind, bounds=False):
        while len(self.binary) % 4:
            self.binary.append(0)
        view = len(self.doc["bufferViews"])
        size = data.nbytes
        self.doc["bufferViews"].append({"buffer": 0, "byteLength": size, "byteOffset": len(self.binary)})
        self.binary.extend(data.tobytes())
        entry = {"bufferView": view, "componentType": component, "count": len(data), "type": kind}
        if bounds:
            entry.update({"min": data.min(axis=0).tolist(), "max": data.max(axis=0).tolist()})
        index = len(self.doc["accessors"])
        self.doc["accessors"].append(entry)
        return index

    def add(self, name, vertices, faces, colors, normals, double):
        nodes = self.doc["nodes"]
        if name not in self.groups:
            self.groups[name] = len(nodes)
            self.doc["scenes"][0]["nodes"].append(len(nodes))
            nodes.append({"name": name, "children": []})
        if len(vertices) > 65535:
            raise ValueError(f"Too many display vertices for {name}")
        # Keep the source normals on solid art and face normals on cutout clusters.
        triangle = vertices[faces]
        normal = np.cross(triangle[:, 1] - triangle[:, 0], triangle[:, 2] - triangle[:, 0])
        valid = np.linalg.norm(normal, axis=1) > 1e-10
        triangle, normal = triangle[valid], normal[valid]
        normal /= np.linalg.norm(normal, axis=1)[:, None]
        shaded = normals[faces[valid]].reshape(-1, 3) if normals is not None else np.repeat(normal, 3, axis=0)
        shaded = shaded / np.maximum(np.linalg.norm(shaded, axis=1)[:, None], 1e-9)
        attributes = {
            "POSITION": self.accessor(triangle.reshape(-1, 3).astype("<f4"), 5126, "VEC3", True),
            "NORMAL": self.accessor(shaded.astype("<f4"), 5126, "VEC3"),
            "COLOR_0": self.accessor(colors[faces[valid]].reshape(-1, 3).astype("<f4"), 5126, "VEC3"),
        }
        meshes = self.doc["meshes"]
        nodes[self.groups[name]]["children"].append(len(nodes))
        nodes.append({"mesh": len(meshes)})
        meshes.append({"primitives": [{"attributes": attributes, "material": int(double)}]})
        return len(triangle)

    def write(self, path):
        self.doc["buffers"] = [{"byteLength": len(self.binary)}]
        doc = json.dumps(self.doc, separators=(",", ":")).encode()
        doc += b" " * (-len(doc) % 4)
        header = struct.pack("<4sIIII", b"glTF", 2, 28 + len(doc) + len(self.binary), len(doc), 0x4E4F534A)
        path.write_bytes(header + doc + struct.pack("<II", len(self.binary), 0x004E4942) + self.binary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("local_assets", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    files = {}
    counts = {}
    pack = AssetPack()
    for source, node_name, name, budget in ASSETS:
        if source not in files:
            files[source] = Glb(args.local_assets / source)
        glb = files[source]
        nodes = [n for n in glb.doc["nodes"] if "mesh" in n and (node_name is None or n["name"] == node_name)]
        if not nodes:
            raise ValueError(f"Missing display mesh {source} {node_name}")
        for node in nodes:
            if any(key in node for key in ("matrix", "translation", "rotation", "scale")):
                raise ValueError(f"Mesh placement changed in {source}: {node.get('name')}")
            for primitive in glb.doc["meshes"][node["mesh"]]["primitives"]:
                count = pack.add(name, *bake(glb, primitive, budget, node_name == "tree_leaves"))
                counts[name] = counts.get(name, 0) + count
    args.output.parent.mkdir(parents=True, exist_ok=True)
    pack.write(args.output)
    print(f"{args.output.name}: {args.output.stat().st_size:,} bytes, {counts}")


if __name__ == "__main__":
    main()
