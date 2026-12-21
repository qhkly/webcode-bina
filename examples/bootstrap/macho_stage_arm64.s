// Standalone compiler-stage trampoline, macOS ARM64.
// Input: exactly arity little-endian u64 lengths, each followed by its bytes.
// Output: raw returned Bytes. Every argument has its own aligned ABI slot.
// With argv "session", each request starts with a byte of value 1, and
// each response starts with its u64 length. EOF between requests is clean.
// Layout: 8 * 65552 argument bytes, 64 argv bytes, 16 spare, 65544 output bytes.
.text
.p2align 2
_start:
  mov x28, #0
  cmp w0, #1
  b.eq Lsetup
  cmp w0, #6
  b.eq Lplan_flag_start
  cmp w0, #7
  b.eq Lplan_flag_start
  cmp w0, #2
  b.ne Lfail
  ldr x9, [x1, #8]
  ldrb w11, [x9]
  cmp w11, #112
  b.eq Lpackage_flag_start
  adr x10, Lsession_flag
  mov x28, #1
  b Lflag_start
Lpackage_flag_start:
  adr x10, Lpackage_flag
  mov x28, #3
  b Lflag_start
Lplan_flag_start:
  adr x10, Lplan_flag
  mov x28, #2
Lflag_start:
  ldr x9, [x1, #8]
Lflag_check:
  ldrb w11, [x9], #1
  ldrb w12, [x10], #1
  cmp w11, w12
  b.ne Lfail
  cbnz w12, Lflag_check
Lsetup:
  sub sp, sp, #144, lsl #12
  sub sp, sp, #224
  cmp x28, #2
  b.eq Lplan_setup
  cmp x28, #3
  b.eq Lpackage
  add x20, sp, #128, lsl #12
  add x20, x20, #128
  str x28, [x20, #72]
Lnext:
  add x20, sp, #128, lsl #12
  add x20, x20, #128
  ldr x28, [x20, #72]
  cbz x28, Lfirst_arg
  mov x0, #0
  add x1, x20, #64
  mov x2, #1
  mov x16, #3
  svc #0x80
  b.cs Lfail
  cbz x0, Lsuccess
  ldrb w9, [x20, #64]
  cmp w9, #1
  b.ne Lfail
Lfirst_arg:
  mov x19, sp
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
  cbnz x28, Lcall
  mov x0, #0
  mov x1, x19
  mov x2, #1
  mov x16, #3
  svc #0x80
  b.cs Lfail
  cbnz x0, Lfail
Lcall:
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
  ldr x28, [x19, #-8]
  cbz x28, Lraw_output
  add x21, x21, #8
  b Lwrite
Lraw_output:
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
  cbnz x28, Lnext
Lsuccess:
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
Lplan_setup:
  // An emitter has five Bytes arguments. Use the unused seventh ABI
  // slot for fixed worker argv, PID, status, and the completed-step mask.
  ldr x9, Larity
  cmp x9, #5
  b.ne Lfail
  add x20, sp, #96, lsl #12
  ldr x9, [x1, #16]
  adr x10, Lphase_command
  stp x9, x10, [x20]
  adr x9, Lphase_trust
  ldr x10, [x1, #24]
  stp x9, x10, [x20, #16]
  ldr x9, [x1, #32]
  ldr x10, [x1]
  stp x9, x10, [x20, #32]
  ldr x9, [x1, #40]
  add x10, x20, #80
  stp x9, x10, [x20, #48]
  stp xzr, xzr, [x20, #64]
  str xzr, [x20, #80]
  str xzr, [x20, #96]
  ldp x9, x10, [x1, #40]
  stp x9, x10, [x20, #112]
  stp xzr, xzr, [sp, #16]
  str xzr, [sp, #32]
Lplan_next:
  mov x9, #3
  str x9, [sp]
  mov w9, #0x0106
  str w9, [sp, #8]
  add x2, sp, #128, lsl #12
  add x2, x2, #128
  mov x9, sp
  add x10, sp, #16
  stp x9, x10, [x2]
  add x9, sp, #32
  stp x9, x9, [x2, #16]
  str x9, [x2, #32]
  add x0, x2, #80
  mov x1, #8
  movk x1, #1, lsl #16
  bl Lbody
  cbnz w0, Lfail
  add x19, sp, #128, lsl #12
  add x19, x19, #208
  ldr x21, [sp, #16]
  ldr x9, [x19]
  cbz x9, Lplan_done
  cmp x9, #1
  b.ne Lfail
  cmp x21, #4
  b.hs Lfail
  ldrb w22, [x19, #8]
  sub w9, w22, #1
  cmp w9, #3
  b.hi Lfail
  add x20, sp, #96, lsl #12
  ldr x9, [x20, #96]
  mov x10, #1
  lsl x10, x10, x22
  tst x9, x10
  b.ne Lfail
  orr x9, x9, x10
  str x9, [x20, #96]
  add x9, sp, #24
  strb w22, [x9, x21]
  add w22, w22, #48
  strb w22, [x20, #80]
  add x0, x20, #88
  ldr x1, [x20]
  mov x2, #0
  mov x3, x20
  add x4, x20, #72
  mov x16, #244
  svc #0x80
  b.cs Lfail
Lplan_wait:
  ldr w0, [x20, #88]
  add x1, x20, #92
  mov x2, #0
  mov x3, #0
  mov x16, #7
  svc #0x80
  b.cc Lplan_child_done
  cmp w0, #4
  b.eq Lplan_wait
  b Lfail
Lplan_child_done:
  ldr w9, [x20, #92]
  cbnz w9, Lfail
  add x21, x21, #1
  str x21, [sp, #16]
  b Lplan_next
Lplan_done:
  cmp x21, #4
  b.ne Lfail
  add x20, sp, #96, lsl #12
  ldp x9, x3, [x20, #112]
  cbz x3, Lsuccess
  // Form <workspace>/ready inside the private staging workspace.
  add x1, x20, #128
  mov x10, x1
  mov x11, #4089
Lplan_path:
  ldrb w12, [x9], #1
  cbz w12, Lplan_suffix
  cbz x11, Lfail
  strb w12, [x10], #1
  sub x11, x11, #1
  b Lplan_path
Lplan_suffix:
  adr x9, Lready_suffix
Lplan_suffix_copy:
  ldrb w12, [x9], #1
  strb w12, [x10], #1
  cbnz w12, Lplan_suffix_copy
  // Publish only a completed pair, and never overwrite the destination.
  mov x0, #-2
  mov x2, x0
  mov x4, #4
  mov x16, #488
  svc #0x80
  b.cs Lfail
  b Lsuccess
Lready_suffix:
  .asciz "/ready"
Lplan_flag:
  .asciz "rebuild-phases"
Lphase_command:
  .asciz "bootstrap-standalone-phase"
Lphase_trust:
  .asciz "--trust-native"
// Package one trusted stream of machine code using Bina's layout, page,
// digest, and signature stages. stdout is private until the caller sees
// success. The normal stage argument and output slots are reused.
Lpackage:
  add x20, sp, #96, lsl #12
  add x1, x20, #128
  mov x2, #8
  bl Lread_exact
  ldp w9, w10, [x20, #128]
  cmp w9, #4
  b.lo Lfail
  cmp w9, #128, lsl #12
  b.hi Lfail
  tst w9, #3
  b.ne Lfail
  sub w11, w10, #1
  cmp w11, #7
  b.hi Lfail
  str x9, [x20]
  str xzr, [x20, #40]
  mov x11, #4
  str x11, [sp, #16]
  str w9, [sp, #24]
  add x9, sp, #2, lsl #12
  str xzr, [x9]
  add x9, sp, #4, lsl #12
  str xzr, [x9]
  lsl w9, w10, #8
  mov w11, #13
  orr w9, w9, w11
  bl Lpack_call
  cmp x21, #8
  b.ls Lfail
  sub x22, x21, #8
  cmp x22, #1, lsl #12
  b.hi Lfail
  ldp w9, w10, [x19, #8]
  cmp w9, #4, lsl #12
  b.lo Lfail
  cmp w9, #132, lsl #12
  b.hi Lfail
  tst w9, #0x3fff
  b.ne Lfail
  lsr w11, w9, #12
  lsl w11, w11, #5
  add w11, w11, #128
  cmp w10, w11
  b.ne Lfail
  ldr x11, [x20]
  add x11, x11, x22
  cmp x11, x9
  b.hi Lfail
  str x22, [x20, #8]
  stp x9, x10, [x20, #16]
  str x9, [x20, #32]
  add x0, x19, #16
  add x1, x20, #256
  mov x2, x22
  bl Lpack_copy
  mov x9, #4
  str x9, [sp, #16]
  mov w9, #4096
  str w9, [sp, #24]
  mov w9, #16
  bl Lpack_call
  cmp x21, #96
  b.ne Lfail
  add x0, x19, #40
  add x1, x20, #3, lsl #12
  add x1, x1, #640
  mov x2, #64
  bl Lpack_copy
Lpack_page:
  ldr x22, [x20, #8]
  str x22, [sp, #16]
  add x0, x20, #256
  add x1, sp, #24
  mov x2, x22
  bl Lpack_copy
  mov x9, #4096
  sub x9, x9, x22
  ldr x10, [x20]
  cmp x10, x9
  csel x22, x10, x9, lo
  sub x10, x10, x22
  str x10, [x20]
  str xzr, [x20, #8]
  add x9, sp, #2, lsl #12
  str x22, [x9]
  add x1, x9, #8
  mov x2, x22
  bl Lread_exact
  mov w9, #23
  bl Lpack_call
  mov x9, #4096
  add x9, x9, #32
  cmp x21, x9
  b.ne Lfail
  add x1, x19, #8
  mov x2, #4096
  bl Lpack_write
  add x0, x19, #8
  add x1, x20, #1, lsl #12
  add x1, x1, #256
  mov x2, #4096
  bl Lpack_copy
  add x0, x19, #1, lsl #12
  add x0, x0, #8
  mov x9, #512
  str x9, [x20, #64]
Lpack_digest:
  add x1, sp, #24
  mov x2, #32
  bl Lpack_copy
  mov x9, #32
  str x9, [sp, #16]
  ldr x10, [x20, #64]
  cmp x10, #1, lsl #12
  b.eq Lpack_padding
  add x0, x20, #1, lsl #12
  add x0, x0, #256
  add x0, x0, x10
  add x10, x10, #512
  str x10, [x20, #64]
  mov x2, #512
  b Lpack_digest_call
Lpack_padding:
  add x0, x20, #3, lsl #12
  add x0, x0, #640
  mov x2, #64
  add x10, x10, #64
  str x10, [x20, #64]
Lpack_digest_call:
  add x9, sp, #2, lsl #12
  str x2, [x9]
  add x1, x9, #8
  bl Lpack_copy
  mov w9, #24
  bl Lpack_call
  cmp x21, #32
  b.ne Lfail
  add x0, x19, #8
  ldr x10, [x20, #64]
  cmp x10, #1, lsl #12
  b.ls Lpack_digest
  ldr x10, [x20, #40]
  add x1, x20, #2, lsl #12
  add x1, x1, #256
  add x1, x1, x10
  mov x2, #32
  bl Lpack_copy
  add x10, x10, #32
  str x10, [x20, #40]
  ldr x9, [x20, #32]
  subs x9, x9, #1, lsl #12
  str x9, [x20, #32]
  b.ne Lpack_page
  ldr x9, [x20]
  cbnz x9, Lfail
  mov x0, #0
  add x1, x20, #128
  mov x2, #1
  mov x16, #3
  svc #0x80
  b.cs Lfail
  cbnz x0, Lfail
  mov x9, #4
  str x9, [sp, #16]
  ldr w9, [x20, #16]
  str w9, [sp, #24]
  ldr x2, [x20, #40]
  add x9, sp, #2, lsl #12
  str x2, [x9]
  add x1, x9, #8
  add x0, x20, #2, lsl #12
  add x0, x0, #256
  bl Lpack_copy
  mov w9, #14
  bl Lpack_call
  ldr x9, [x20, #24]
  cmp x21, x9
  b.ne Lfail
  add x1, x19, #8
  mov x2, x21
  bl Lpack_write
  b Lsuccess
Lpack_call:
  str x30, [x20, #56]
  str w9, [sp, #8]
  mov x9, #3
  str x9, [sp]
  add x2, sp, #128, lsl #12
  add x2, x2, #128
  mov x9, sp
  add x10, sp, #16
  stp x9, x10, [x2]
  add x9, sp, #2, lsl #12
  add x10, sp, #4, lsl #12
  stp x9, x10, [x2, #16]
  str x10, [x2, #32]
  add x0, x2, #80
  mov x1, #8
  movk x1, #1, lsl #16
  bl Lbody
  cbnz w0, Lfail
  add x20, sp, #96, lsl #12
  add x19, sp, #128, lsl #12
  add x19, x19, #208
  ldr x21, [x19]
  ldr x30, [x20, #56]
  ret
Lpack_copy:
  cbz x2, Lpack_copied
Lpack_copy_byte:
  ldrb w9, [x0], #1
  strb w9, [x1], #1
  subs x2, x2, #1
  b.ne Lpack_copy_byte
Lpack_copied:
  ret
Lpack_write:
  mov x25, x1
  mov x26, x2
Lpack_write_loop:
  cbz x26, Lreturn
  mov x0, #1
  mov x1, x25
  mov x2, x26
  mov x16, #4
  svc #0x80
  b.cs Lfail
  cbz x0, Lfail
  cmp x0, x26
  b.hi Lfail
  add x25, x25, x0
  sub x26, x26, x0
  b Lpack_write_loop
Lpackage_flag:
  .asciz "package-machine"
  .p2align 2

Lsession_flag:
  .asciz "session"
.p2align 3
  .ascii "BINASR04"
Larity:
  .quad 0
Lbody:
