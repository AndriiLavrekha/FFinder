# ADR 0006 — Private named pipe ownership

Proposed for review, 2026-12-21.

The portable process and its clients share one account. A predictable pipe name alone does not authenticate either endpoint. Derive the segment from the process user SID. Use a protected owner-only DACL, reject remote connections and compare the impersonation token SID before dispatch. Watcher events remain internal.

Clients check the owner of the connected handle before writing any query. In the IPC boundary only, call [GetSecurityInfo](https://learn.microsoft.com/en-us/windows/win32/api/aclapi/nf-aclapi-getsecurityinfo) with SE_KERNEL_OBJECT and OWNER_SECURITY_INFORMATION. Copy the SID while the descriptor remains live, then free the descriptor with LocalFree. The handle is borrowed from PipeHandle and remains owned by it. Reject failures and owner mismatches. Keep identification-only impersonation.

This checks account ownership, not executable authenticity or separation between processes under the same account. Privileged administrators are outside the trust boundary. Verify with a real same-account round trip and a two-account negative test before shipping.

## Phase 7 amendment

A server holds one named event in the global Windows namespace for the case-normalized pipe name. The event exists only to reserve the name across the gaps between accepting clients. It has the same owner-only access policy as the pipe. CreateEventW atomically distinguishes the first creator from later opens. A sibling file opened without sharing protects a configuration used with different pipes. Both guards are held from before configuration loading until host teardown. File presence alone never indicates ownership.

The pending accept has a drop guard. Stop, callback failure and unwinding must cancel and drain before releasing the operation storage and completion event. Validate by forcing a tick unwind and rebinding the pipe.
