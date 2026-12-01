# SSC FoE asynchronous adapter: stage 1

> Historical stage 1 design note. The repository now also contains an async
> firmware-upgrade core and target runner, exercised by host integration tests.
> Real SSC, target Flash and master integration remain to be verified; see
> [open issues](../open-issues.md) and the [porting workflow](../../.agents/skills/embed-ldr-ecat-porting/references/workflow.md).

This stage adds a single-flight packet gate and an SSC callback wrapper. The
wrapper accepts `bDataFollowing` explicitly and exposes a main-loop poll call.
The gate copies one packet into caller-owned fixed storage, starts an
application-owned operation once, returns the configured BUSY code while that
operation is pending, and only returns success/error when SSC retries the same
packet.

## Stage 1 boundary

`ecat_foe_ssc_async` and `ecat_foe_ssc_on_data_following()` provide the packet
retry boundary, not an asynchronous firmware-upgrade implementation. The
wrapper uses the synchronous core for WRQ validation, while DATA work is
delegated to callbacks. The stage 1 gate alone does not implement firmware
upgrades. The current repository also provides an asynchronous core and target
runner that can be connected to this gate; the complete path has host tests,
but still requires validation on the actual SSC, target and master.

## Callback contract

- `start` is called exactly once for a newly received DATA block. It must copy
  any state it needs other than the supplied packet, which remains valid in the
  adapter buffer until the retry is acknowledged or the operation is aborted.
- `start` and `poll` return `PENDING`, `COMPLETE`, or `FAILED`. A failed start
  or poll is followed by one `abort` call. `abort` must therefore be safe after
  partial start failure.
- While pending, a callback retry must have identical bytes, length, and
  `data_following`. Matching retries return BUSY without re-running `start`;
  a different packet returns the configured packet error and does not replace
  the outstanding block. The standalone gate retains the operation; the SSC
  wrapper treats that error as terminal, aborts pending work, and closes the
  core session. BUSY must be distinct from both configured error codes.
- After `poll` reaches a terminal state, the next identical SSC callback retry
  receives success or the configured operation error. The adapter does not
  send protocol responses itself; SSC sends the response based on the callback
  return value.
- The application must call `ecat_foe_ssc_async_poll()` regularly from its main
  loop. Calls into the callback, poll, and abort functions must be serialized.
- `data_following` is passed through unchanged. In the reported SSC 5.12 source,
  it is derived from whether the current packet fills the available mailbox
  payload; `false` indicates a short/final block, and zero-length termination
  must be tested separately. The source package is not included in this repo,
  so this observation is not independently reproducible from this checkout.
- A nonzero timeout uses unsigned wrap-safe tick arithmetic and must be less
  than half the 32-bit tick range. On timeout the backend is aborted and the
  outstanding packet remains held until SSC retries it and receives the error,
  or the application explicitly aborts the transaction.

## Verification

`tests/test_ssc_async_gate.c` exercises packet retention, duplicate retries,
unexpected packet rejection, `data_following`, zero-length termination,
timeout, and single-call abort behavior with a host mock. It does not verify the
SSC binary, the async core (not implemented in this stage), a real Flash driver,
a board, or a master.

The current `tests/test_core_async.c` and `tests/test_end_to_end_multitransport.c`
exercise the SSC adapter through the unified transfer manager, including
`bDataFollowing`, BUSY, polling and retry. `tests/test_ssc_async_adapter.c`
checks that an unbound or arbitrary gate cannot bypass that manager. These are
host tests, not validation against a real SSC stack or target hardware.
