//! Prints the graphics adapters and monitors Crest Studios sees.
//!
//!     cargo run -p crest-platform --example sysinfo

fn main() {
    match crest_platform::gpu::adapters() {
        Ok(list) => {
            for a in list {
                println!(
                    "[{}] {}  vendor={:?}  vram={} MB{}  encoder-hint={}",
                    a.index,
                    a.name,
                    a.vendor,
                    a.dedicated_vram_mb,
                    if a.software { "  (software)" } else { "" },
                    a.vendor.encoder_family().unwrap_or("-"),
                );
                for m in a.monitors {
                    println!(
                        "     {}  {}x{} at ({}, {})  rotation {}°",
                        m.device_name, m.width, m.height, m.left, m.top, m.rotation
                    );
                }
            }
        }
        Err(e) => eprintln!("could not list adapters: {e}"),
    }
}
