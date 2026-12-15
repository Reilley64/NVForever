//! Generation only: Linux's normal exit_now uses _exit, bypassing LLVM's atexit write.
//! Keep the same run and log shutdown as engine/nvforever/src/bin/nvforever.rs.
fn main() {
    unsafe extern "C" {
        fn __llvm_profile_write_file() -> i32;
    }

    let exit = nvforever::run();
    // SAFETY: the instrumented binary links compiler-rt's profiling runtime. Write
    // exactly once, from the main thread, before exit_now skips the exit handlers.
    if exit.is_success() && unsafe { __llvm_profile_write_file() } != 0 {
        eprintln!("LLVM could not write the training profile");
        nvforever::exit_now(bevy::app::AppExit::error());
    }
    nvforever::exit_now(exit)
}
