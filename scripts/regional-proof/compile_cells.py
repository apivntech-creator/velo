#!/usr/bin/env python3
"""Compile the selected subgraph once, then distribute complete edges to cells."""
from import_osm import (
    parse_xml,select,make_edges,SNAPSHOT,BOTH,W,B,emit,within,blocked_node,common_block,
)
from collections import Counter
from pathlib import Path
import argparse,json

BOX=(1066990000,107896216,1067180000,107940000)
SPLIT=1067134711
PROOFS=[
    ("Huỳnh Mẫn Đạt to Hẻm 49/22 Nguyễn Hữu Cảnh",366388178,5777090984,True,True),
    ("Return via Cầu Phú An",5777090984,366388178,True,True),
    ("Cầu Phú An: west to east",4636963244,383595862,True,True),
    ("Cầu Phú An: east to west",383595862,4636963244,True,True),
    ("Đường Ngô Tất Tố: with one-way",1894611487,1769496222,True,True),
    ("Đường Ngô Tất Tố: against one-way; no bike detour inside cells",1769496222,1894611487,True,False),
    ("Walk connection only to eastern limit",366388178,1774287449,True,False),
    ("Reverse travel from eastern limit",1774287449,366388178,True,True),
]
EXTRA=[5757778743,5757778744,4066912632,411918546,11849763458,12304021074,728690560,728690562,411918642]

# HTTP transfer and resource integrity are upstream of this script. Inputs:
# an exact transport.osm from prepare.py, and pinned E7 cell boundaries.
def sign(a,b,p):
    return (b[0]-a[0])*(p[1]-a[1])-(b[1]-a[1])*(p[0]-a[0])

def intersects(a,b,c,d):
    return sign(a,b,c)*sign(a,b,d)<0 and sign(c,d,a)*sign(c,d,b)<0

def inside(q,poly):
    x,y=q[:2]
    odd=False
    for p,r in zip(poly,poly[1:]):
        if (p[1]>y)!=(r[1]>y) and x<((r[0]-p[0])*(y-p[1])/(r[1]-p[1])+p[0]):
            odd=not odd
    return odd

def crosses(a,b,poly):
    return inside(a,poly) or inside(b,poly) or any(intersects(a,b,p,q) for p,q in zip(poly,poly[1:]))


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("work",type=Path)
    parser.add_argument("out",type=Path)
    cfg=parser.parse_args()
    out=cfg.out
    out.mkdir(exist_ok=True,parents=True)
    if not __debug__:raise SystemExit("Validation requires Python assertions enabled")
    from prepare import SHA
    audit=json.loads((cfg.work/"data-audit.json").read_text())
    if audit["sha256"]!=SHA or audit["transport_refs"]["status"]!=0:
        raise SystemExit("Run prepare.py on the pinned extract first")
    nodes,ways,rels=parse_xml(cfg.work/"transport.osm")
    eligible,excluded,counts,restriction_evidence=select(nodes,ways,rels)
    edges,skips=make_edges(nodes,ways,eligible,BOX)
    used={edge[key] for edge in edges for key in ("from","to")}
    node_records={i:{"id":i,"lon_e7":nodes[i][0],"lat_e7":nodes[i][1]} for i in sorted(used)}
    ways_used={edge["way"] for edge in edges}
    blocked=sorted({w for excluded_ways in excluded.values() for w in excluded_ways})
    assert not ways_used.intersection(blocked)
    source={str(i):ways[i][0] for i in sorted(ways_used)}
    edge_ids={e["id"] for e in edges}
    assert len(edge_ids)==len(edges)
    # Every retained edge is one consecutive pair in the original way.
    # Retain E7 vertices rather than joining the endpoints across an exclusion.
    for edge in edges:
        i,seg=edge["way"],edge["segment"]
        refs=ways[i][0][seg:seg+2]
        if edge["reverse"]:refs.reverse()
        assert refs==[edge["from"],edge["to"]]
        assert not any(blocked_node(nodes[n][2]) for n in refs)
        assert edge["flags"]&BOTH == eligible[i][int(edge["reverse"])]
    assertions=[{"name":name,"from":u,"to":v,"walk":w,"bike":b}
                for name,u,v,w,b in PROOFS]
    anchors=sorted({n for _,u,v,_,_ in PROOFS for n in (u,v)}|set(EXTRA))
    assert set(anchors)<=used
    ref={"snapshot":SNAPSHOT,"split_e7":SPLIT,
        "anchors":anchors,"witnesses":assertions,"nodes":list(node_records.values()),
        "edges":edges,"source_ways":source,"forbidden":blocked}
    ref_bytes,ref_digest=emit(out/"reference.json",ref)
    # The reference is finalized before any cell assignment. Any complete
    # edge crossing the cut without an original OSM vertex is a hard failure,
    # not an invitation to drop it or invent a straight-line join.
    owners={1:[],2:[]}
    for e in edges:
        x,y=nodes[e["from"]][0],nodes[e["to"]][0]
        if min(x,y)<SPLIT<max(x,y):
            raise ValueError(("Unsplit edge needs a different seam",e))
        owner=1 if max(x,y)<=SPLIT else 2
        owners[owner].append({k:e[k] for k in ("id","from","to","flags","hw_code")})
    entries=[];seen={};pack_counts=[]
    west,south,east,north=BOX
    for i,name in [(1,"west"),(2,"east")]:
        ids={e[k] for e in owners[i] for k in ("from","to")}
        seen[i]=ids
        bounds={"west":west if i==1 else SPLIT,"east":SPLIT if i==1 else east,"south":south,"north":north}
        row={"id":i,"neighbor":3-i,"profiles":BOTH,"bounds":bounds}
        value={**row,"schema":1,"snapshot":SNAPSHOT,
            "nodes":[node_records[n] for n in sorted(ids)],"edges":owners[i]}
        n,digest=emit(out/f"{name}.json",value)
        assert n<=512*1024 and len(ids)<=4096 and len(owners[i])<=8192
        entries.append({**row,"bytes":n,"sha256":digest})
        pack_counts.append(dict(name=name,nodes=len(ids),directed_edges=len(owners[i]),bytes=n))
    portals=sorted(seen[1]&seen[2])
    assert portals and all(nodes[i][0]==SPLIT for i in portals)
    manifest={"schema":1,"snapshot":SNAPSHOT,"semantics":"directed-edge-v1","shards":entries,"portals":portals}
    size,digest=emit(out/"manifest.json",manifest)
    assert {e["id"] for group in owners.values() for e in group}==edge_ids
    assert portals==[5757778743]
    assert set([35113525,1125163242])<=set(excluded["private_or_limited_access"])
    assert 1366273358 in excluded["unknown_mode"]
    assert ways[35113525][1]["access"]=="private" and ways[1125163242][1]["access"]=="permit"
    assert ways[1366273358][1]["bicycle"]=="unknown"
    assert ways[165400090][1]["oneway"]=="yes"
    assert ways[469364050][1]["bridge"]=="yes"
    for r in (14868148,15868617):
        assert all(kind!="way" or member not in ways_used for kind,member,role in rels[r][0])
    # Use the mapped Rạch Văn Thánh water ring as a local negative check,
    # not as evidence of hydraulic/vertical clearance or nationwide safety.
    ring=ways[51253502][0]
    assert ring[0]==ring[-1] and ways[51253502][1]["natural"]=="water"
    polygon=[nodes[n]for n in ring]
    overlapping={e["way"] for e in edges if crosses(nodes[e["from"]],nodes[e["to"]],polygon)}
    assert overlapping=={469364050,609967146}
    assert all(ways[i][1].get("bridge")=="yes" for i in overlapping)
    in_box_excluded={reason:sorted(w for w in ids if any(within(nodes[n],BOX) for n in ways[w][0]))
                     for reason,ids in excluded.items()}
    # Audit original tags and missingness separately from the routing layers.
    keep={"highway","name","foot","bicycle","access","vehicle","oneway","oneway:bicycle","oneway:foot",
          "surface","layer","bridge","tunnel","incline","ele","lit","sidewalk","cycleway"}
    tags={i:{k:v for k,v in ways[i][1].items() if k in keep} for i in sorted(ways_used)}
    audit={"source":"© OpenStreetMap contributors, ODbL 1.0; via BBBike",
        "snapshot":SNAPSHOT,"west_south_east_north_e7":BOX,"portal_osm_nodes":portals,
        "manifest_bytes":size,"manifest_sha256":digest,"packs":pack_counts,
        "reference_json_bytes":ref_bytes,"reference_sha256":ref_digest,
        "in_cell_way_ids":len(ways_used),"nodes":len(used),"directed_edges":len(edges),
        "walk_edges":sum(bool(e["flags"]&W) for e in edges),"bike_edges":sum(bool(e["flags"]&B) for e in edges),
        "in_cell_skipped_segments":dict(skips),"transport_window_excluded_ways":{k:len(v) for k,v in excluded.items()},
        "restriction_relation_counts":dict(counts),"restriction_relations":restriction_evidence,
        "restricted_way_witnesses":[35113525,1125163242,1366273358],
        "elevation_present_node_count":sum("ele" in nodes[n][2] for n in used),
        "transport_window_ref_check":"0 missing way-node refs; 0 missing relation-member refs",
        "in_cell_exclusions":in_box_excluded,
        "water_ring":51253502,"crossing_bridge_way_ids":sorted(overlapping),
        "source_tags":tags}
    emit(out/"audit.json",audit)
    print(json.dumps({k:v for k,v in audit.items() if k not in ("source_tags","restriction_relations")},indent=2))
if __name__=="__main__":
    main()
