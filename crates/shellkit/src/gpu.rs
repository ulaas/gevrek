//! The graphics device the shell's surfaces share.

use egui_wgpu::wgpu;

/// The device, its queue and the card they are of.
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter: wgpu::Adapter,
}

/// The graphics device every surface draws with.
/// Make the graphics device beside the shell, from its start on: the
/// first surface that opens takes it. (It was made when the first surface
/// opened, on the thread that draws, after the shell had waited for the
/// window manager with nothing to do.) Nothing is sent where no adapter
/// or no device is to be had: the first surface then asks itself, for
/// the surface it has, and says what is wrong.
pub fn gpu_ahead(instance: wgpu::Instance) -> std::sync::mpsc::Receiver<Gpu> {
    let (made, coming) = std::sync::mpsc::channel();
    let started = std::thread::Builder::new()
        .name("gevrek-shell-gpu".to_string())
        .spawn(move || {
            let Ok(adapter) = pollster::block_on(
                instance.request_adapter(&wgpu::RequestAdapterOptions::default()),
            ) else {
                return;
            };
            // (A panel draws little, and is there all day: memory is set
            // aside in small pieces.)
            let Ok((device, queue)) =
                pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                    ..Default::default()
                }))
            else {
                return;
            };
            let _ = made.send(Gpu {
                device,
                queue,
                adapter,
            });
        });
    if let Err(error) = started {
        log::debug!("the graphics device is made when the first surface opens: {error}");
    }
    coming
}
