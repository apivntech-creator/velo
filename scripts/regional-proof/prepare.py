#!/usr/bin/env python3
"""Verify an existing local BBBike PBF and extract a small, referentially audited test window.
No downloads. Do not feed output into public routing without reviewing access and turn semantics."""
import argparse, hashlib, json, os, shutil, subprocess, sys
from pathlib import Path

SOURCE = "https://download.bbbike.org/osm/bbbike/Saigon/Saigon.osm.pbf"
MD5 = "a53d09ad9fb8f3885206da7c4f9a373e"
SHA = "6f2fc93145966739bdbdcb8d6ddc277aff1b27e29a6cfc4fac45cb40024c4819"
SIZE = 15912924
BOX = "106.685,10.749,106.719,10.795"

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument("pbf",type=Path)
    ap.add_argument("out",type=Path)
    ap.add_argument("--osmium",default="osmium")
    ap.add_argument("--local-only",action="store_true",help="Skip city fileinfo/check-refs on a constrained test host")
    cfg=ap.parse_args()
    work=cfg.out.resolve()
    work.mkdir(exist_ok=True,parents=True)
    osmium=shutil.which(cfg.osmium)
    if not osmium: raise SystemExit("osmium-tool 1.18.0 required")
    binary=Path(osmium).resolve()
    pbf=cfg.pbf.resolve()
    if pbf.stat().st_size != SIZE: raise SystemExit("Incorrect PBF size")
    digests=[hashlib.md5(),hashlib.sha256()]
    with pbf.open("rb") as f:
        while data:=f.read(2**20):
            for h in digests: h.update(data)
    md5,sha=(h.hexdigest() for h in digests)
    if md5!=MD5 or sha!=SHA: raise SystemExit("Unverified PBF checksum")
    report=dict(source=SOURCE,md5_href=SOURCE.rsplit("/",1)[0]+"/CHECKSUM.txt",bytes=SIZE,md5=md5,sha256=sha,
                credit="© OpenStreetMap contributors, ODbL 1.0; extract via BBBike",
                bbox=BOX,tools=subprocess.check_output([binary,"--version"],text=True).splitlines()[:2])
    os.environ["OSMIUM_POOL_THREADS"]="1"
    def run(key,*args,allow_missing=False,save=True):
        print("osmium",key,flush=True)
        run=subprocess.run([binary,*args],cwd=work,capture_output=True,text=True)
        if run.returncode:
            if not (allow_missing and run.returncode==1 and "missing:" in run.stderr):
                sys.exit(run.stderr)
        if save:
            report[key]=dict(status=run.returncode,summary=run.stderr.strip().splitlines())
        return run.stdout
    if not cfg.local_only:
        info=json.loads(run("fileinfo","fileinfo","-e","--no-crc","-j",pbf,save=False))
        report["snapshot"]=info["header"]["option"].get("osmosis_replication_timestamp")
        report["city_counts"]=info["data"]["count"]
        if report["snapshot"]!="2026-12-12T00:00:00Z": raise SystemExit("Unexpected snapshot date")
        if not info["data"]["objects_ordered"]: raise SystemExit("Unordered input")
        run("city_refs","check-refs","-r",pbf,allow_missing=True)
    # Include full ways even if their other vertices are outside the window.
    # Complete relevant restriction relations; unrelated long-distance route
    # and boundary parents may remain partial and are NOT considered proof.
    run("selection","extract","-s","smart","-S","types=restriction,restriction:foot,restriction:bicycle",
        "-b",BOX,pbf,"-o","window.osm.pbf","-O",save=False)
    run("window_refs","check-refs","-r","window.osm.pbf",allow_missing=True)
    run("transport","tags-filter","window.osm.pbf","nw/highway","n/barrier","n/access","w/natural=water","w/waterway",
        "r/type=restriction*","r/restriction*","-o","transport.osm.pbf","-O",save=False)
    run("transport_refs","check-refs","-r","transport.osm.pbf")
    run("xml","cat","transport.osm.pbf","-o","transport.osm","-O",save=False)
    report["window_bytes"]=(work/"window.osm.pbf").stat().st_size
    report["transport_bytes"]=(work/"transport.osm.pbf").stat().st_size
    (work/"data-audit.json").write_text(json.dumps(report,ensure_ascii=False,indent=2)+"\n")
    print(json.dumps(report,ensure_ascii=False,indent=2))

if __name__=="__main__": main()
