# Annotated code: `secure_auth.cc` (observed, not inferred)

`chrome.dll` SHA-256 `e9b2aac2f02d7a1016a2279d1b5cbb23967ff85d3b1f8eaf1cd93ac2cf293937`,
image base `0x180000000`. Offsets are RVAs into `.text`; the log lines carry the
source path `..\..\gologin\license\secure_auth.cc` and a line number, which is how
each block below was matched to the stderr text seen at runtime.

## 1. `api_domain` comes from a pref and is regex-validated — `secure_auth.cc:101`

```
18907b8d6  lea r9, [0x194c69030]        ; "gologin.api_domain"
18907b8fb  call 0x18907c2a0             ; GetStringPref(...)
...
18907d9c0  lea rdx, [0x194c69520]       ; ^https?:\/\/([a-zA-Z0-9](...)...)$
18907d9c7  lea r15, [0x194c69564]       ; end iterator of the previous match
18907d9d4  call 0x183b16040             ; regex search
18907d9d9  cmp rax, r15
18907d9dc  jne 0x18907ecc8              ; no match -> fallback
18907d9e2  movsx rax, [rsi+0x77]        ; std::string size()
18907d9f2  jne 0x18907da06              ; non-empty -> keep the pref value
18907d9f4  jmp 0x18907db78              ; empty -> default
```

The fallback builds the default from two constants:

```
18907dba8  movabs rax, 0x2f2f3a7370747468   ; "https://"
18907dbc0  lea rdx, [0x194c69578]           ; "api.gologin.com"
18907dbd3..  call 0x182e10ab0               ; concatenate
```

then logs at `secure_auth.cc:101`:

```
18907dcad  lea rdx, [0x194c69588]           ; "Using API Domain: "
18907dcb4  mov r8d, 0x12
```

Confirmed: the value is a **preference**, is matched against a dotted-host regex,
and any value that fails the match is replaced by `https://api.gologin.com` — so
a bare `127.0.0.1` or `localhost` is discarded, exactly as observed.

## 2. Request: `machineId` + `pubKey`, endpoint appended

```
18907e4dd  lea rax, [0x194ab7f98]      ; "machineId"  (len 9)
18907e575  lea rdx, [0x194c69b28]      ; "/profile-params-session-token" (len 0x1d)
18907e592  movups xmm0, [0x194c69b28+…]  ; SIMD copy of the literal
18907e5b9  call 0x1890801f0            ; POST
```

`0x18907e53b mov ecx, 0x20` sizes the buffer before the URL copy: 32 bytes, the
raw public key that then goes to hex.

## 3. The token's claim is `pubKey`

```
18908c40c  lea rsi, [0x194c69d48]      ; "pubKey"
18908c42c  movsx rbx, [rdi+0x37]       ; compare length …
18908c444  cmp rbx, 6                  ; … against 6
```

A miss logs `secure_auth.cc:0x14e` (334) — the line seen in stderr:

```
1890827f2  lea rdx, [0x194c694c0]  ; "..\..\gologin\license\secure_auth.cc"
189082801  mov r8d, 0x14e
189082817  lea rdx, [0x194c69900]  ; "Failed to extract server public key from JWT"
```

## 4. The key must decode to exactly 32 bytes

```
189082aef  mov r8d, 0x162          ; secure_auth.cc:354
189082b05  lea rdx, [0x194c69930]  ; "Converted to bytes: "
189082b45  lea rdx, [0x194c6995c]  ; " (Byte count: "
189082b65  lea rdx, [0x194c698b0]  ; " bytes)"
189082c39  call 0x189084690        ; SetServerPublicKey(bytes) -> bool
189082c8d  lea rdx, [0x194c69978]  ; "Authentication completed successfully" (line 0x16d = 365)
189082cda  lea rdx, [0x194c69958]  ; "Failed to set server public key"      (line 0x167 = 359)
```

Line 365 is the success line we see on every working run, so this is the block
that finishes authentication.

## 5. Response fields

`passkey_key` is compared as a literal on the envelope:

```
18907f7d5  mov byte ptr [rsp+0x97], 0xb
18907f7e5  lea r13, [0x194c696e8]   ; "passkey_key"
18907f812  movabs rax, 0x5f79656b73736170   ; "passkey_"
```

`message` and `nonce` are assembled the same way for the encrypted body, and
`nonce` is length-checked with 5 on the error path (`Missing message or nonce in
response`, `secure_auth.cc:0x…`).

## 6. What the code does *not* contain

No `Signature verification` path in the token parser: `jwt_validator.cc` reports
"Signature verification passed (not implemented, always true)" and the parser
only reads the structure, `exp`, and now `pubKey`. There is also no
`orbita.config` schema — `license.cc` only `stat`s the file.

## Reproducing this

Ghidra's full auto-analysis of the 358 MB DLL did not finish inside a 2 h budget,
so these blocks come from capstone over RIP-relative references to the known
strings. Addresses are stable for this build only.

