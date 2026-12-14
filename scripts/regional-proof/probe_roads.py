#!/usr/bin/env python3
"""Run the 12 fixed Vietnam road sampling requests using a host JNI library.

Only local data. This is not a device or field benchmark. Sampling is deliberately
near *named*, bidirectionally mapped roads, not arbitrary valid front doors.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import struct
import subprocess
import tempfile
import zipfile

from build_roads import NODE, RUN

PIN = "ba45eb58ef90ce8832a95aaa591ef38d645f001b3700dfeacadbae58e3afa484"
REQUESTS = [
    ("Hà Nội",(21.032,105.85),(21.023,105.858)),
    ("TP.HCM",(10.771,106.69),(10.78,106.706)),
    ("Đà Nẵng",(16.062,108.218),(16.06,108.242)),
    ("Mai Châu",(20.659,105.073),(20.666,105.084)),
    ("Phú Quốc",(10.215,103.957),(10.23,103.97)),
    ("Buôn Ma Thuột",(12.67,108.031),(12.684,108.05)),
    ("Cần Thơ",(10.032,105.781),(10.043,105.778)),
    ("Hạ Long",(20.955,107.078),(20.946,107.097)),
    ("Cầu Phú An",(10.791,106.705),(10.791,106.716)),
    ("Lạng Sơn",(21.857,106.75),(21.842,106.765)),
    ("Huế",(16.475,107.58),(16.46,107.595)),
    ("Cà Mau",(9.183,105.146),(9.183,105.161))
]


def window(archive, p, q, pad=0.016):
    def span(a, b):
        return range(math.floor((min(a, b) - pad) * 40), math.floor((max(a, b) + pad) * 40) + 1)
    keys = []
    out = bytearray()
    for x in span(p[1], q[1]):
        for y in span(p[0], q[0]):
            key = f"roads/{x}_{y}"
            if key in archive.NameToInfo:
                payload = archive.read(key)
                out.extend(struct.pack("<I", len(payload)))
                out.extend(payload)
                keys.append(key)
    if not keys or len(keys) > 64 or len(out) > 6 * 1024**2:
        raise ValueError("test window outside Android budget")
    return out, keys


def near(archive, p):
    _, keys = window(archive, p, p, 0.006)
    best, point = float("inf"), None
    for key in keys:
        raw, pos = archive.read(key), 8
        while pos < len(raw):
            a, b, _, length, count = RUN.unpack_from(raw, pos)
            pos += RUN.size
            name = raw[pos:pos+length].decode()
            pos += length
            if (a & b & 5) == 5 and name:
                for i in range(count):
                    node_id, x, y = NODE.unpack_from(raw, pos + i * NODE.size)
                    distance = (x/1e7 - p[1])**2 + (y/1e7 - p[0])**2
                    if distance < best:
                        best, point = distance, (y / 1e7, x / 1e7, name, node_id)
            pos += count * NODE.size
    if point is None:
        raise ValueError("no named bidirectional anchor")
    return point


def run(archive, temp, proc):
    def serve(p, q, profile, zoom):
        values = ("test.window", profile, *p[:2], *q[:2], zoom)
        proc.stdin.write(" ".join(map(str, values)) + "\n")
        proc.stdin.flush()
        ms, response = proc.stdout.readline().split(" ", 1)
        return float(ms), json.loads(response)

    rows = []
    for name, start, end in REQUESTS:
        p, q = near(archive, start), near(archive, end)
        data, keys = window(archive, p, q)
        test_window = temp / "test.window"
        row = dict(place=name, origin=p, destination=q, window=len(data), cells=len(keys), links=[])
        for mode in ("walk", "bike"):
            for reverse in (False, True):
                a, b = (q, p) if reverse else (p, q)
                test_window.write_bytes(data)
                ms, reply = serve(a, b, mode, 0)
                initial = reply.get("error_code")
                expanded = False
                if initial == "unreachable":
                    try:
                        larger, more = window(archive, a, b, 0.050)
                    except ValueError:
                        larger = None
                    if larger and len(larger) <= 3 * 1024**2:
                        expanded = True
                        test_window.write_bytes(larger)
                        extra, result = serve(a, b, mode, 0)
                        ms += extra
                        row["retry_bytes"] = len(larger)
                        row["retry_cells"] = len(more)
                        if result.get("ok"):
                            reply = result
                points = reply.get("coordinates", [])
                cells = {(math.floor(x*40), math.floor(y*40)) for x, y in points}
                ok = reply["ok"]
                if ok and (len(points) < 2 or reply["profile"] != mode or not reply["maneuvers"]):
                    raise ValueError("incomplete route response")
                status = reply.get("error") or reply.get("error_code")
                row["links"].append(dict(mode=mode, reverse=reverse, ok=ok, status=status,
                                         initial=initial, expanded=expanded,
                                         preview_only=reply.get("preview_only", False),
                                         time_ms=round(ms, 2), meters=round(reply.get("distance_m", 0), 1),
                                         points=len(points), grid_cells=len(cells)))
        visible, _ = window(archive, p, p, 0.017)
        test_window.write_bytes(visible)
        _, result = serve(p, p, "walk", 16)
        row["visible_features"] = len(result.get("features", []))
        print(name, row["visible_features"], [(x["meters"] or x["status"]) for x in row["links"]])
        rows.append(row)
    return rows


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("atlas", type=Path)
    parser.add_argument("jni", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with args.atlas.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != PIN:
            raise ValueError("not the pinned edition")
    with tempfile.TemporaryDirectory() as work, zipfile.ZipFile(args.atlas) as archive:
        java = Path(__file__).with_name("VeloNative.java")
        subprocess.run(["javac", "-d", work, str(java)], check=True)
        islands = Path(__file__).resolve().parents[2] / "app/src/main/assets/data/vn_islands.geojson"
        cmd = ["java", "-cp", work, "vn.velo.trail.nativebridge.VeloNative", str(args.jni.resolve()), str(islands)]
        with subprocess.Popen(cmd, cwd=work, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as proc:
            try:
                rows = run(archive, Path(work), proc)
            finally:
                proc.stdin.close()
        if proc.returncode:
            raise RuntimeError("JNI process failed")
        args.output.write_text(json.dumps(rows, indent=2, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    main()
