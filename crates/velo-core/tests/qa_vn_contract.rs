use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use velo_core::vietnam::{
    build_search_index, is_open_sea_route, parse_islands_geojson, search_places,
    validate_vietnam_dataset,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut res = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        res |= ((b & 0x7f) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some(res);
        }
        shift += 7;
    }
    None
}

fn collect_pbf_glyphs(dir: &std::path::Path) -> HashSet<u32> {
    let mut ids = HashSet::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let raw = std::fs::read(entry.unwrap().path()).unwrap();
        let mut pos = 0usize;
        while pos < raw.len() {
            let tag = read_varint(&raw, &mut pos).unwrap();
            let wt = tag & 7;
            if wt == 2 {
                let len = read_varint(&raw, &mut pos).unwrap() as usize;
                let sub = &raw[pos..pos + len];
                pos += len;
                if (tag >> 3) == 1 {
                    let mut j = 0usize;
                    while j < sub.len() {
                        let stag = read_varint(sub, &mut j).unwrap();
                        let swt = stag & 7;
                        if swt == 2 {
                            let slen = read_varint(sub, &mut j).unwrap() as usize;
                            let gsub = &sub[j..j + slen];
                            j += slen;
                            if (stag >> 3) == 3 {
                                let mut k = 0usize;
                                while k < gsub.len() {
                                    let gtag = read_varint(gsub, &mut k).unwrap();
                                    let gwt = gtag & 7;
                                    match gwt {
                                        0 => {
                                            let v = read_varint(gsub, &mut k).unwrap();
                                            if (gtag >> 3) == 1 {
                                                ids.insert(v as u32);
                                            }
                                        }
                                        2 => {
                                            let gl = read_varint(gsub, &mut k).unwrap() as usize;
                                            k += gl;
                                        }
                                        5 => k += 4,
                                        1 => k += 8,
                                        _ => break,
                                    }
                                }
                            }
                        } else if swt == 0 {
                            read_varint(sub, &mut j);
                        } else if swt == 5 {
                            j += 4;
                        } else if swt == 1 {
                            j += 8;
                        }
                    }
                }
            }
        }
    }
    ids
}

#[test]
fn test_qa_vn_contract_positive_and_negative() {
    let root = repo_root();
    let contract_raw =
        std::fs::read_to_string(root.join("Neon").join("qa").join("vn-contract.json")).unwrap();
    let contract: Value = serde_json::from_str(&contract_raw).unwrap();

    let islands_str =
        std::fs::read_to_string(root.join("app/src/main/assets/data/vn_islands.geojson")).unwrap();
    let cities_str =
        std::fs::read_to_string(root.join("app/src/main/assets/data/vn_cities.geojson")).unwrap();
    let hanoi_str =
        std::fs::read_to_string(root.join("app/src/main/assets/data/hanoi_search.json")).unwrap();

    let glyphs = collect_pbf_glyphs(&root.join("app/src/main/assets/fonts/Noto Sans Regular"));
    let report = validate_vietnam_dataset(&islands_str, Some(&glyphs));
    assert!(report.ok, "Vietnam dataset validation failed: {:?}", report.errors);

    // Search tests from vn-contract.json (accented + unaccented)
    let mut index = build_search_index(&islands_str, &cities_str, &hanoi_str);
    // Add a synthetic street entry to verify archipelago vs street disambiguation
    index.push(velo_core::vietnam::SearchPlace {
        id: "street.test.hoang_sa".into(),
        name: "Đường Hoàng Sa".into(),
        kind: "street".into(),
        lat: 10.79,
        lon: 106.70,
        subtitle: "Quận 1, TP. HCM".into(),
        zoom_target: 16.8,
    });

    for req in contract["required"].as_array().unwrap() {
        let expected_id = req["id"].as_str().unwrap();
        for q in req["queries"].as_array().unwrap() {
            let res = search_places(q.as_str().unwrap(), &index, 5);
            assert!(!res.is_empty(), "No search result for query {:?}", q);
            assert_eq!(res[0].id, expected_id, "Archipelago must rank top for query {:?}", q);
            assert_eq!(res[0].kind, "archipelago");
        }
    }
    let street_res = search_places("Duong Hoang Sa", &index, 5);
    assert_eq!(street_res[0].kind, "street");

    // Never route across open sea
    let parsed_islands = parse_islands_geojson(&islands_str).unwrap();
    assert!(is_open_sea_route(16.0544, 108.2208, 16.50, 112.00, &parsed_islands));
    assert!(is_open_sea_route(12.24, 109.19, 9.80, 114.00, &parsed_islands));
    assert!(!is_open_sea_route(21.0315, 105.8525, 21.0242, 105.8576, &parsed_islands));

    // NEGATIVE TEST 1: Missing group caught
    let missing_ts = islands_str.replace("vn.truong_sa", "vn.other");
    let r_miss = validate_vietnam_dataset(&missing_ts, Some(&glyphs));
    assert!(!r_miss.ok, "Must catch missing vn.truong_sa");

    // NEGATIVE TEST 2: Reversed IDs caught
    let swapped = islands_str
        .replace("vn.hoang_sa", "TMP_HS")
        .replace("vn.truong_sa", "vn.hoang_sa")
        .replace("TMP_HS", "vn.truong_sa");
    let r_swap = validate_vietnam_dataset(&swapped, Some(&glyphs));
    assert!(!r_swap.ok, "Must catch reversed IDs");

    // NEGATIVE TEST 3: Missing Vietnamese glyph caught
    let mut broken_glyphs = glyphs.clone();
    broken_glyphs.remove(&('Đ' as u32));
    broken_glyphs.remove(&('ả' as u32));
    let r_glyph = validate_vietnam_dataset(&islands_str, Some(&broken_glyphs));
    assert!(!r_glyph.ok, "Must catch missing Vietnamese glyphs");
}
