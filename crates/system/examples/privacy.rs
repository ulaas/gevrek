//! Who uses the microphone, the camera and the screen now, as the shell
//! would show it:
//!
//!     cargo run -p gevrek-system --example privacy
fn main() {
    let found = gevrek_system::privacy::in_use();
    println!("microphone: {:?}", found.microphone);
    println!("camera:     {:?}", found.camera);
    println!("screen:     {:?}", found.screen);
}
