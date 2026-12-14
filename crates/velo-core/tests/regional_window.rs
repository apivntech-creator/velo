use velo_core::regional::{roads, route};
use velo_core::tracking::TravelProfile::{Bike, Walk};

type Point = (u64, i32, i32);
fn tile(a: Point, b: Point, f: u16, r: u16) -> Vec<u8> {
    let mut body = b"VR01".to_vec();
    for i in [a.1 / 250_000, a.2 / 250_000] {
        body.extend((i as u16).to_le_bytes());
    }
    body.extend(f.to_le_bytes());
    body.extend(r.to_le_bytes());
    body.push(8);
    let name = "Đường \"Thử\"";
    body.extend((name.len() as u16).to_le_bytes());
    body.extend(2_u16.to_le_bytes());
    body.extend(name.as_bytes());
    for (id, x, y) in [a, b] {
        body.extend(id.to_le_bytes());
        body.extend(x.to_le_bytes());
        body.extend(y.to_le_bytes());
    }
    let mut v = (body.len() as u32).to_le_bytes().to_vec();
    v.extend(body);
    v
}

const A: Point = (1, 1_050_240_000, 200_010_000);
const B: Point = (2, 1_050_260_000, 200_010_000);
const C: Point = (3, 1_050_285_000, 200_010_000);
const P: (f64, f64) = (20.001, 105.024);
const Q: (f64, f64) = (20.001, 105.0285);

#[test]
fn regional_seam_uses_identity_and_direction() {
    let l = tile(A, B, 5, 1);
    let r = tile(B, C, 5, 5);
    for data in [[&l[..], &r[..]].concat(), [&r[..], &l[..]].concat()] {
        let result = route(&data, Bike, P, Q).unwrap();
        assert!(result.ok && result.distance_m > 460. && result.distance_m < 480.);
        assert_eq!(result.coordinates.len(), 3);
        assert!(!route(&data, Bike, Q, P).unwrap().ok);
        assert!(route(&data, Walk, Q, P).unwrap().ok);
        let halfway = route(&data, Bike, (20.001, 105.025), Q).unwrap();
        assert!(halfway.ok && halfway.distance_m < result.distance_m - 100.);
        let json = roads(&data, Bike, P.0, P.1, 15.).unwrap();
        let features: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(features["features"][0]["properties"]["n"], "Đường \"Thử\"");
    }
    let distinct = [l.clone(), tile((200, B.1, B.2), C, 5, 5)].concat();
    assert!(!route(&distinct, Walk, P, Q).unwrap().ok);
    let conflict = [l, tile((2, B.1 + 1, B.2), C, 5, 5)].concat();
    assert_eq!(route(&conflict, Walk, P, Q).unwrap_err(), "node_conflict");
}

#[test]
fn invalid_cells_and_overlong_snap_do_not_guess() {
    let data = tile(A, B, 5, 1);
    for n in 0..data.len() {
        assert!(route(&data[..n], Walk, P, Q).is_err());
    }
    let duplicate = [data.clone(), data.clone()].concat();
    assert_eq!(route(&duplicate, Walk, P, Q).unwrap_err(), "bad_cell");
    assert!(route(&tile(A, B, 0, 0), Walk, P, Q).is_err());
    assert!(route(&tile(A, B, 8, 0), Walk, P, Q).is_err());
    let displaced = (20.00131, P.1);
    assert_eq!(
        route(&data, Walk, displaced, (20.001, 105.026)).unwrap_err(),
        "off_road"
    );
    assert!(!route(&data, Walk, (16.1, 108.22), P).unwrap().ok);
    assert!(!route(&data, Walk, P, (20.001, 105.024)).unwrap().ok);
}
