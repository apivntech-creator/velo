"""Conservative, offline test-bed importer; not a model of Vietnamese traffic law."""
from collections import Counter, defaultdict
from decimal import Decimal
from pathlib import Path
from xml.etree import ElementTree as ET
import hashlib, json, math

W, B = 1, 4
STAIRS, CROSSING, PATH, BRIDGE, TUNNEL = 16, 32, 64, 256, 512
BOTH = W | B
SNAPSHOT = 20261212000000
ROADS = {"residential":6,"living_street":6,"unclassified":7,"tertiary":8,
         "secondary":9,"primary":10,"service":6,"tertiary_link":8}
PATHS = {"footway":1,"pedestrian":1,"path":1,"steps":1,"cycleway":1}
YES = {"yes","designated","permissive","official"}
NO = {"no","private","use_sidepath","dismount","destination","customers","agricultural","delivery"}
DENY = NO | {"permit","residents","forestry","emergency","restricted","military","unknown"}

def dumps(obj):
    return json.dumps(obj,ensure_ascii=False,sort_keys=True,separators=(",",":")).encode()+b"\n"

def emit(path,obj):
    data=dumps(obj)
    path.write_bytes(data)
    return len(data),hashlib.sha256(data).hexdigest()

def e7(v):
    n=Decimal(v)*10_000_000
    if n!=int(n): raise ValueError("sub E7 precision")
    return int(n)

def parse_xml(path):
    nodes,ways,relations={}, {}, {}
    for _,e in ET.iterparse(path,events=("end",)):
        if e.tag not in ("node","way","relation"): continue
        i=int(e.attrib["id"])
        tags={t.attrib["k"]:t.attrib["v"] for t in e.iterfind("tag")}
        if e.tag=="node":
            nodes[i]=(e7(e.attrib["lon"]),e7(e.attrib["lat"]),tags)
        elif e.tag=="way":
            ways[i]=([int(nd.attrib["ref"]) for nd in e.iterfind("nd")],tags)
        else:
            relations[i]=([(m.attrib["type"],int(m.attrib["ref"]),m.attrib["role"]) for m in e.iterfind("member")],tags)
        e.clear()
    tables={"node":nodes,"way":ways,"relation":relations}
    missing_nodes=sum(n not in nodes for refs,_ in ways.values() for n in refs)
    missing_members=sum(i not in tables[k] for members,_ in relations.values() for k,i,_ in members)
    if missing_nodes or missing_members: raise ValueError((missing_nodes,missing_members))
    return nodes,ways,relations

def restriction_exclusions(rels):
    blocked_ways=set()
    blocked_nodes=set()
    categories=Counter()
    evidence=[]
    for key,(members,t) in sorted(rels.items()):
        if not (t.get("type","").startswith("restriction") or any(k.startswith("restriction") for k in t)):continue
        ids=[i for kind,i,_ in members if kind=="way"]
        via=[i for kind,i,_ in members if kind=="node"]
        # Exclude every participating way, even if a mode might have an
        # exception. Do not flatten a turn restriction into a legal edge.
        blocked_ways.update(ids); blocked_nodes.update(via)
        cat="via_way" if any(k=="way" and role=="via" for k,_,role in members) else "via_node_or_other"
        categories[cat]+=1
        evidence.append({"relation":key,"shape":cat,"ways":ids,"nodes":via})
    return blocked_ways,blocked_nodes,categories,evidence

def common_block(t):
    if t.get("access") in DENY: return "private_or_limited_access"
    if "access" in t and t["access"] not in YES: return "unknown_access"
    if "barrier" in t and t["barrier"]!="no": return "barrier"
    if any(":conditional" in k or k.startswith(("restriction","access:","foot:","vehicle:","bicycle:")) for k in t):
        return "conditional_or_subtype"
    if t.get("construction") or t.get("proposed") or t.get("disused") or t.get("area")=="yes": return "not_linear_or_not_open"
    if any(t.get(k) for k in ("ford","winter_road","seasonal","ice_road","toll","opening_hours","route","conveying")):
        return "unverified_special_use"
    return None

def classify(t):
    h=t.get("highway")
    reason=common_block(t)
    if reason: return reason
    if h not in ROADS and h not in PATHS: return "unmodeled_highway"
    if t.get("service") in {"driveway","parking_aisle","emergency_access","drive-through","loading_dock"}:
        return "limited_service"
    if "junction" in t or any(k.startswith("oneway:") and k not in ("oneway:bicycle","oneway:foot") for k in t):
        return "unverified_direction"
    if any("opposite" in v or "reversible" in v for k,v in t.items() if k.startswith(("oneway","cycleway"))):
        return "unverified_direction"
    if any(k in t and t[k] not in YES|NO for k in ("foot","bicycle","vehicle")):
        return "unknown_mode"
    def yes(key,default):
        return t[key] in YES if key in t else default
    # Deliberately explicit fixture defaults, not verified legal status:
    # ordinary streets admit walking and bicycles unless restricted;
    # path/footway require a positive bicycle tag, steps are never ridden.
    foot=yes("foot",h!="cycleway")
    bike=yes("bicycle",yes("vehicle",h in ROADS or h=="cycleway")) and h!="steps"
    ahead=back=0
    for allow,mask,direction in [(foot,W,t.get("oneway:foot","no")),
           (bike,B,t.get("oneway:bicycle",t.get("oneway","no")))]:
        if not allow:continue
        if direction not in ("no","false","0","yes","true","1","-1"):return "unverified_direction"
        if direction!="-1":ahead|=mask
        if direction in ("no","false","0","-1"):back|=mask
    if not (ahead|back):return "no_eligible_mode"
    extra=0
    if h=="steps":extra|=STAIRS
    if h in PATHS:extra|=PATH
    if t.get("footway")=="crossing":extra|=CROSSING
    if t.get("bridge","no")!="no":extra|=BRIDGE
    if t.get("tunnel","no")!="no":extra|=TUNNEL
    return (ahead,back,extra,ROADS.get(h,PATHS.get(h)))

def select(nodes,ways,relations):
    blocked,via,counts,relation_evidence=restriction_exclusions(relations)
    eligible={};excluded=defaultdict(list)
    for wid,(refs,t) in sorted(ways.items()):
        if not t.get("highway"):continue
        policy=classify(t)
        if wid in blocked or any(n in via for n in refs):
            excluded["restriction_or_via"].append(wid)
        elif isinstance(policy,str):excluded[policy].append(wid)
        elif len(refs)<2 or len(refs)>2**20-1 or wid>=2**42:excluded["invalid_way"].append(wid)
        else:eligible[wid]=policy
    return eligible,excluded,counts,relation_evidence

def blocked_node(t):
    return common_block(t) or any(k in t and t[k] not in YES for k in ("foot","vehicle","bicycle")) or t.get("highway")=="motorway_junction"

def distance_m(a,b):
    lon,lat,lon2,lat2=[math.radians(q/1e7) for q in (*a[:2],*b[:2])]
    return 12742000*math.asin(math.sqrt(math.sin((lat2-lat)/2)**2+math.cos(lat)*math.cos(lat2)*math.sin((lon2-lon)/2)**2))

def within(q,bounds):
    x,y=q[:2]
    w,s,e,n=bounds
    return w<=x<=e and s<=y<=n

def make_edges(nodes,ways,eligible,bounds):
    edges=[]
    skips=Counter()
    for wid,(ahead,back,extra,hw) in eligible.items():
        refs,_=ways[wid]
        for i,(u,v) in enumerate(zip(refs,refs[1:])):
            a,b=nodes[u],nodes[v]
            if not within(a,bounds) or not within(b,bounds): continue
            if blocked_node(a[2]) or blocked_node(b[2]):
                skips["access_or_barrier_node"]+=1; continue
            if not 0.1<=distance_m(a,b)<=2000:
                skips["degenerate"]+=1;continue
            for reverse,mask in [(False,ahead),(True,back)]:
                if mask:
                    f,t=(v,u) if reverse else (u,v)
                    eid=(wid<<21)|((i+1)<<1)|int(reverse)
                    edges.append({"id":eid,"from":f,"to":t,"flags":mask|extra,
                         "hw_code":hw,"way":wid,"segment":i,"reverse":reverse})
    return edges,skips
