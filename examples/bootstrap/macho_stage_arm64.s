// Standalone compiler-stage trampoline, macOS ARM64.
// Input: exactly arity little-endian u64 lengths, each followed by its bytes.
// Output: raw returned Bytes. Every argument has its own aligned ABI slot.
// Layout: 8 * 65552 argument bytes, 64 argv bytes, 16 spare, 65544 output bytes.
.text
.p2align 2
_start:
  sub sp, sp, #144, lsl #12
  sub sp, sp, #224
  mov x19, sp
  add x20, sp, #128, lsl #12
  add x20, x20, #128
  mov x21, #0
  ldr x22, Larity
Larg:
  mov x1, x19
  mov x2, #8
  bl Lread_exact
  ldr x23, [x19]
  cmp x23, #16, lsl #12
  b.hi Lfail
  add x1, x19, #8
  mov x2, x23
  bl Lread_exact
  str x19, [x20, x21, lsl #3]
  add x19, x19, #16, lsl #12
  add x19, x19, #16
  add x21, x21, #1
  cmp x21, x22
  b.lo Larg
  // Reject trailing data before invoking the application.
  add x19, x20, #80
  mov x0, #0
  mov x1, x19
  mov x2, #1
  mov x16, #3
  svc #0x80
  b.cs Lfail
  cbnz x0, Lfail
  mov x0, x19
  mov x1, #8
  movk x1, #1, lsl #16
  mov x2, x20
  bl Lbody
  cbnz w0, Lfail
  add x19, sp, #128, lsl #12
  add x19, x19, #208
  ldr x21, [x19]
  cmp x21, #16, lsl #12
  b.hi Lfail
  add x19, x19, #8
Lwrite:
  cbz x21, Ldone
  mov x0, #1
  mov x1, x19
  mov x2, x21
  mov x16, #4
  svc #0x80
  b.cs Lfail
  cbz x0, Lfail
  cmp x0, x21
  b.hi Lfail
  add x19, x19, x0
  sub x21, x21, x0
  b Lwrite
Ldone:
  mov x0, #0
  b Lexit
Lfail:
  mov x0, #125
Lexit:
  mov x16, #1
  svc #0x80
  brk #0
Lread_exact:
  mov x25, x1
  mov x26, x2
Lread:
  cbz x26, Lreturn
  mov x0, #0
  mov x1, x25
  mov x2, x26
  mov x16, #3
  svc #0x80
  b.cs Lfail
  cbz x0, Lfail
  cmp x0, x26
  b.hi Lfail
  add x25, x25, x0
  sub x26, x26, x0
  b Lread
Lreturn:
  ret
.p2align 3
Larity:
  .quad 0
Lbody:
