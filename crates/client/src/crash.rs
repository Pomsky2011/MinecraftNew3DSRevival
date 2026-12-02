//! What a crash does (DESIGN.md §13, 2026-12-02): a Rust panic, or a CPU exception (a data abort, a
//! prefetch abort, an undefined instruction), shows what happened on the bottom screen and writes it
//! to `crash.txt` beside the game's data, then START goes back to the Homebrew Launcher. The
//! addresses become function names with the build's `.elf`
//! (`arm-none-eabi-addr2line -fCe target/armv6k-nintendo-3ds/release/lcer-client.elf <address>`).

use std::fmt::Write;

/// Where the report is written.
const PATH: &str = "sdmc:/3ds/lce-revival/crash.txt";

/// The main thread's exception handler runs on a stack of its own, so a broken stack (the likely
/// cause of some faults) doesn't take the report down with it.
#[repr(C, align(8))]
struct HandlerStack([u8; 32 * 1024]);
static mut STACK: HandlerStack = HandlerStack([0; 32 * 1024]);

/// libctru's markers: run the handler on the faulting thread's own stack; write the exception's
/// data on the handler's stack.
const ON_FAULTING_STACK: *mut core::ffi::c_void = 1 as *mut _;
const DATA_ON_HANDLER_STACK: *mut ctru_sys::ERRF_ExceptionData = core::ptr::null_mut();

/// Catches panics everywhere and the main thread's CPU exceptions; call first thing on the main
/// thread.
pub fn install() {
    std::panic::set_hook(Box::new(|info| {
        let mut text = format!("LCE Revival {} panicked\n\n", env!("LCER_COMMIT"));
        let _ = writeln!(text, "{info}");
        report(&text);
    }));
    // SAFETY: the stack is only ever the handler's; its top is one past its end.
    unsafe {
        let top = (&raw mut STACK).cast::<u8>().add(size_of::<HandlerStack>());
        ctru_sys::threadOnException(Some(on_exception), top.cast(), DATA_ON_HANDLER_STACK);
    }
}

/// Catches CPU exceptions on another thread (on its own stack); call first thing on it.
pub fn install_on_thread() {
    // SAFETY: a plain setting of this thread's exception handler.
    unsafe {
        ctru_sys::threadOnException(Some(on_exception), ON_FAULTING_STACK, DATA_ON_HANDLER_STACK);
    }
}

unsafe extern "C" fn on_exception(
    excep: *mut ctru_sys::ERRF_ExceptionInfo,
    regs: *mut ctru_sys::CpuRegisters,
) {
    // SAFETY: the kernel hands the handler both, filled in.
    let (e, r) = unsafe { (&*excep, &*regs) };
    let kind = match e.type_ {
        0 => "prefetch abort",
        1 => "data abort",
        2 => "undefined instruction",
        3 => "floating point exception",
        _ => "CPU exception",
    };
    let mut text = format!("LCE Revival {} crashed: {kind}\n\n", env!("LCER_COMMIT"));
    let _ = match e.type_ {
        0 => writeln!(text, "running code at {:#010x} (fsr {:#x})", e.far, e.fsr),
        1 => writeln!(
            text,
            "touching memory at {:#010x} (fsr {:#x})",
            e.far, e.fsr
        ),
        _ => Ok(()),
    };
    let _ = writeln!(text, "pc {:#010x}  lr {:#010x}", r.pc, r.lr);
    let _ = writeln!(text, "sp {:#010x}  cpsr {:#010x}", r.sp, r.cpsr);
    for (i, pair) in r.r.chunks(2).enumerate() {
        let _ = write!(text, "r{:<2} {:#010x}  ", i * 2, pair[0]);
        if let Some(b) = pair.get(1) {
            let _ = write!(text, "r{:<2} {b:#010x}", i * 2 + 1);
        }
        text.push('\n');
    }
    report(&text);
}

/// Writes the report out and shows it on the bottom screen until START, then leaves.
fn report(text: &str) -> ! {
    let saved = std::fs::write(PATH, text).is_ok();
    // SAFETY: the bottom screen becomes a plain text console (whatever drew there is done).
    unsafe {
        ctru_sys::consoleInit(ctru_sys::GFX_BOTTOM, core::ptr::null_mut());
    }
    print!("\x1b[2J{text}\n");
    if saved {
        println!("Written to {PATH}");
    }
    println!("\nSTART: back to the Homebrew Launcher");
    loop {
        // SAFETY: plain service calls; the services are up for as long as the app.
        unsafe {
            ctru_sys::hidScanInput();
            if ctru_sys::hidKeysDown() & ctru_sys::KEY_START != 0 {
                break;
            }
            ctru_sys::gfxFlushBuffers();
            ctru_sys::gfxSwapBuffers();
            ctru_sys::gspWaitForEvent(ctru_sys::GSPGPU_EVENT_VBlank0, true);
        }
    }
    std::process::exit(1)
}
