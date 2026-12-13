+++
title = "MadSim Determinism, Fault Injection & Verification"
paths = [
    "crates/cladefs/tests/**",
    "crates/fault_injection/**",
    "crates/host_fs/**",
    "scripts/**",
]
symbols = [
    "buggify",
    "MadSim",
    "fault_proxy",
    "Injector",
    "HostFs",
]
+++

## MadSim Isolation & Determinism

- **No mutable process-wide statics (`High`):** MadSim runs every simulated
  host in one process on one thread. Mutable `static` and `thread_local!`
  variables in crates MadSim runs leak state across hosts and survive simulated
  host kills (boards 5450, 7451). Keep per-host state on `Host` / `Daemon`.
- **Future size / stack overflow (`High`):** Deeply nested unboxed `async fn`
  futures overflow MadSim's small task stacks (boards 16216, 16246, 16249,
  16360). Flag large stack frames in async state machines (`Box::pin` large
  sub-futures).
- **Determinism under one seed (`High`):** Never use non-deterministic
  `HashMap` iteration order, OS wall-clock `std::time::Instant` / `SystemTime`,
  or unseeded RNG in code exercised by MadSim (board 16322).
- **Clean host restart & shutdown (`High`):** Simulated host panics/restarts
  must not leave old incarnation timers or tasks running past the new init
  (board 16201), and cells must not be dropped unclosed with a waiting close
  (board 16323).

## Verification Stack & Anti-Flakiness

- **No racy wall-clock assertions (`Medium`):** Avoid tight wall-clock
  deadlines (e.g. 50 ms or 1 s) or measuring request durations while requests
  are still in flight under parallel CI load (boards 16196, 16213, 16349,
  16966).
- **New subsystems ship with verification (`Medium`):** New daemon storage
  paths must use `host_fs::Fs`, wire into MadSim / `fault_proxy` / `transient`
  fault windows, and cover edge bounds (`0`, `1`, `MAX`, `MAX+1`, corrupt)
  without bending test inputs around bugs.
