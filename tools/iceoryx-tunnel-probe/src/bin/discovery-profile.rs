//! Isolate service enumeration from rendering, audio and network traffic.
use iceoryx2::prelude::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;

struct Counting;
static LIVE: AtomicIsize = AtomicIsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(p, layout) };
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let iterations = args.get(1).map(|v| v.parse()).transpose()?.unwrap_or(10000);
    let mut config = iceoryx2::config::Config::global_config().clone();
    let root = std::env::temp_dir().join(format!("iox-discovery-profile-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    config
        .global
        .set_root_path(&iceoryx2_bb_system_types::path::Path::new(
            root.to_str().unwrap().as_bytes(),
        )?);
    let node = NodeBuilder::new()
        .config(&config)
        .create::<ipc::Service>()
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let _service = node
        .service_builder(&ServiceName::new("profile-enumeration")?)
        .publish_subscribe::<u64>()
        .create()
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let start = Instant::now();
    let baseline = LIVE.load(Ordering::Relaxed);
    println!("READY pid={} iterations={iterations}", std::process::id());
    for i in 1..=iterations {
        ipc::Service::list(&config, |_| CallbackProgression::Continue)
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        if i % 1000 == 0 {
            println!(
                "scans={i} seconds={:.3} rust_live_delta={}",
                start.elapsed().as_secs_f64(),
                LIVE.load(Ordering::Relaxed) - baseline
            );
        }
    }
    Ok(())
}
