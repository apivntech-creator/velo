// Approximate short GPS segments using equirectangular projection.
#[no_mangle]
pub extern "C" fn segment(lat:f64, lon:f64, next_lat:f64, next_lon:f64, secs:f64, accuracy:f64, bike:i32) -> f64 {
    if !(accuracy >= 0.0 && accuracy <= 35.0 && secs > 0.0) { return -1.; }
    let y = next_lat - lat;
    let x = ((next_lon - lon + 540.) % 360. - 180.) * ((lat+next_lat)*0.5).to_radians().cos();
    let meters = (x*x+y*y).sqrt()*111195.;
    if secs>90. || meters > secs * (if bike==1 {22.} else {4.5}) + accuracy {return -2.;}
    if meters < (accuracy*0.6).max(3.) {return 0.;}
    meters
}
