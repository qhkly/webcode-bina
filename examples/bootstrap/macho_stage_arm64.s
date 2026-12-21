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
  mov x25, #0
  cmp w0, #1
  b.eq Lsetup
  cmp w0, #6
  b.ne Lskip_emit_destination
  ldr x9, [x1, #8]
  ldrb w9, [x9]
  cmp w9, #101
  b.ne Lplan_flag_start
  ldr x25, [x1, #40]
  b Lemit_arena_flag_start
Lskip_emit_destination:
  cmp w0, #7
  b.eq Lplan_flag_start
  cmp w0, #5
  b.eq Lemit_arena_flag_start
  cmp w0, #3
  b.eq Lscan_window_flag_start
  cmp w0, #4
  b.eq Lemit_file_flag_start
  cmp w0, #2
  b.ne Lfail
  ldr x9, [x1, #8]
  ldrb w11, [x9]
  cmp w11, #112
  b.eq Lpackage_flag_start
  cmp w11, #101
  b.eq Lemit_flag_start
  adr x10, Lsession_flag
  mov x28, #1
  b Lflag_start
Lemit_arena_flag_start:
  mov x27, x1
  ldr x9, [x1, #32]
  adr x10, Lemit_arena_flag
Lemit_arena_flag_check:
  ldrb w11, [x9], #1
  ldrb w12, [x10], #1
  cmp w11, w12
  b.ne Lfail
  cbnz w12, Lemit_arena_flag_check
  mov x26, #1
  b Lemit_executable_flag_start
Lscan_window_flag_start:
  mov x27, x1
  ldr x9, [x1, #8]
  ldrb w9, [x9]
  cmp w9, #101
  b.eq Lemit_disk_flag_start
  mov x28, #8
  adr x10, Lscan_window_flag
  b Lflag_start
Lemit_disk_flag_start:
  adr x10, Lemit_disk_flag
  mov x28, #9
  b Lflag_start
Lemit_file_flag_start:
  mov x26, #0
  mov x27, x1
  ldr x9, [x27, #8]
  ldrb w9, [x9, #5]
  cmp w9, #101
  b.eq Lemit_executable_flag_start
  adr x10, Lemit_machine_flag
  mov x28, #5
  b Lflag_start
Lemit_executable_flag_start:
  adr x10, Lemit_executable_flag
  mov x28, #6
  b Lflag_start
Lemit_flag_start:
  adr x10, Lemit_machine_flag
  mov x28, #4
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
  cmp x28, #6
  b.ne Lsetup_emit
  sub sp, sp, #264, lsl #12
Lsetup_emit:
  cmp x28, #4
  b.lo Lbase_setup
  sub sp, sp, #128, lsl #12
Lbase_setup:
  sub sp, sp, #144, lsl #12
  sub sp, sp, #224
  cmp x28, #2
  b.eq Lplan_setup
  cmp x28, #3
  b.eq Lpackage
  cmp x28, #9
  b.eq Lemit_disk
  cmp x28, #4
  b.eq Lemit_machine
  cmp x28, #5
  b.hs Lemit_file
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
  mov x1, x19
  bl Lrequire_eof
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
  mov x27, #1
  mov x1, x19
  mov x2, x21
  bl Lpack_write_fd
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
Lrequire_eof:
  mov x0, #0
  mov x2, #1
  mov x16, #3
  svc #0x80
  b.cs Lfail
  cbnz x0, Lfail
  ret
Lread_exact:
  mov x0, #0
Lread_exact_fd:
  mov x15, x0
  mov x25, x1
  mov x26, x2
Lread:
  cbz x26, Lreturn
  mov x0, x15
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
Lopen_regular_file:
  mov x1, #260
  mov x2, #0
  mov x16, #5
  svc #0x80
  b.cs Lfail
  mov x27, x0
  sub sp, sp, #160
  mov x1, sp
  mov x16, #339
  svc #0x80
  b.cs Lfail
  ldrh w10, [sp, #4]
  ldr x9, [sp, #96]
  add sp, sp, #160
  and w10, w10, #0xf000
  cmp w10, #8, lsl #12
  b.ne Lfail
  ret
Lseek_file:
  mov x2, #0
  mov x16, #199
  svc #0x80
  b.cs Lfail
  ret
Lclose_file:
  mov x0, x27
  mov x16, #6
  svc #0x80
  b.cs Lfail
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
  cmp w22, #51
  b.hs Lplan_emit_candidate
Lplan_worker:
  ldr x1, [x20]
  mov x3, x20
Lplan_spawn:
  add x0, x20, #88
  mov x2, #0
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
// For an ordinary linked unit, only Bina runs the emit operation.
Lplan_emit_candidate:
  ldr x9, [x20, #112]
  add x10, x20, #256
  add x11, x10, #1, lsl #12
  mov w12, #4000
Lplan_emit_base:
  ldrb w13, [x9], #1
  cbz w13, Lplan_emit_suffix
  cbz w12, Lfail
  sub w12, w12, #1
  strb w13, [x10], #1
  strb w13, [x11], #1
  b Lplan_emit_base
Lplan_emit_suffix:
  cmp w22, #51
  b.ne Lplan_emitter_suffix
  adr x9, Lcompiler_unit
  adr x12, Lcompiler_destination
  adr x13, Lcompiler_export
  b Lplan_emit_suffixes
Lplan_emitter_suffix:
  adr x9, Lemitter_unit
  adr x12, Lemitter_destination
  adr x13, Lemitter_export
Lplan_emit_suffixes:
  str x13, [x20, #152]
Lplan_emit_unit_path:
  ldrb w13, [x9], #1
  strb w13, [x10], #1
  cbnz w13, Lplan_emit_unit_path
Lplan_emit_dest_path:
  ldrb w13, [x12], #1
  strb w13, [x11], #1
  cbnz w13, Lplan_emit_dest_path
  add x0, x20, #256
  bl Lopen_regular_file
  mov x25, x9
  bl Lclose_file
  mov x9, #65534
  cmp x25, x9
  b.hi Lplan_worker
  ldr x1, [x20, #40]
  adr x9, Lemit_executable_flag
  stp x1, x9, [x20, #128]
  add x9, x20, #256
  str x9, [x20, #144]
  adr x10, Lemit_arena_flag
  add x9, x9, #1, lsl #12
  stp x10, x9, [x20, #160]
  str xzr, [x20, #176]
  add x3, x20, #128
  b Lplan_spawn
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
Lcompiler_unit:
  .asciz "/compiler.bpk"
Lemitter_unit:
  .asciz "/emitter.bpk"
Lcompiler_destination:
  .asciz "/ready/compiler.native"
Lemitter_destination:
  .asciz "/ready/emitter.native"
Lcompiler_export:
  .asciz "compile_pipeline"
Lemitter_export:
  .asciz "emit_stage"
  .p2align 2
// Package one trusted stream of machine code using Bina's layout, page,
// digest, and signature stages. stdout is private until the caller sees
// success. The normal stage argument and output slots are reused.
Lpackage:
  add x20, sp, #96, lsl #12
  add x1, x20, #128
  mov x2, #8
  bl Lread_exact
  ldp w9, w10, [x20, #128]
Lpack_begin:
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
  stp xzr, xzr, [x20, #40]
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
  cmp x22, #2, lsl #12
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
  add x1, x20, #4, lsl #12
  add x1, x1, #640
  mov x2, #64
  bl Lpack_copy
Lpack_page:
  ldr x10, [x20, #8]
  mov x9, #4096
  cmp x10, x9
  csel x22, x10, x9, lo
  sub x10, x10, x22
  str x10, [x20, #8]
  str x22, [sp, #16]
  ldr x10, [x20, #48]
  add x0, x20, #256
  add x0, x0, x10
  add x10, x10, x22
  str x10, [x20, #48]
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
  add x9, sp, #2, lsl #12
  str x22, [x9]
  add x1, x9, #8
  mov x2, x22
  cmp x28, #6
  b.eq Lpack_page_memory
  bl Lread_exact
  b Lpack_page_ready
Lpack_page_memory:
  ldr x11, [x20, #104]
  add x0, sp, #272, lsl #12
  add x0, x0, #224
  add x0, x0, x11
  add x11, x11, x22
  str x11, [x20, #104]
  bl Lpack_copy
Lpack_page_ready:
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
  add x1, x20, #2, lsl #12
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
  add x0, x20, #2, lsl #12
  add x0, x0, #256
  add x0, x0, x10
  add x10, x10, #512
  str x10, [x20, #64]
  mov x2, #512
  b Lpack_digest_call
Lpack_padding:
  add x0, x20, #4, lsl #12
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
  add x1, x20, #3, lsl #12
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
  cmp x28, #6
  b.eq Lpack_sign
  add x1, x20, #128
  bl Lrequire_eof
Lpack_sign:
  mov x9, #4
  str x9, [sp, #16]
  ldr w9, [x20, #16]
  str w9, [sp, #24]
  ldr x2, [x20, #40]
  add x9, sp, #2, lsl #12
  str x2, [x9]
  add x1, x9, #8
  add x0, x20, #3, lsl #12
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
  cmp x28, #6
  b.ne Lsuccess
  ldp x9, x10, [x20, #16]
  add x9, x9, x10
  ldr x2, [x20, #112]
  cmp x2, x9
  b.ne Lfail
  add x1, sp, #400, lsl #12
  add x1, x1, #224
  ldr x24, [x20, #120]
  cbnz x24, Lstage_image
  mov x28, #0
  bl Lpack_write
  b Lsuccess
Lstage_image:
  mov x28, #7
  mov x0, x24
  mov x1, #2561
  mov x2, #448
  mov x16, #5
  svc #0x80
  b.cs Lfail
  mov x27, x0
  ldr x2, [x20, #112]
  add x1, sp, #400, lsl #12
  add x1, x1, #224
  bl Lpack_write_fd
  mov x0, x27
  mov x16, #95
  svc #0x80
  b.cs Lstage_image_fail
  mov x0, x27
  mov x16, #6
  svc #0x80
  b.cs Lstage_image_fail
  b Lsuccess
Lstage_image_fail:
  mov x0, x24
  mov x16, #10
  svc #0x80
  b Lfail
Lpack_call:
  mov x11, #0
Lnative_call:
  str x30, [x20, #56]
  str w9, [sp, #8]
  mov x9, #3
  str x9, [sp]
  add x2, sp, #128, lsl #12
  add x2, x2, #128
  mov x9, sp
  cbnz x11, Lnative_emit_args
  add x10, sp, #16
  stp x9, x10, [x2]
  add x9, sp, #2, lsl #12
  add x10, sp, #4, lsl #12
  mov x11, x10
  b Lnative_remaining_args
Lnative_emit_args:
  add x10, sp, #16, lsl #12
  add x10, x10, #16
  stp x9, x10, [x2]
  add x9, sp, #32, lsl #12
  add x9, x9, #32
  add x10, sp, #48, lsl #12
  add x10, x10, #48
  add x11, sp, #64, lsl #12
  add x11, x11, #64
Lnative_remaining_args:
  stp x9, x10, [x2, #16]
  str x11, [x2, #32]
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
Lpack_buffer:
  ldr x10, [x20, #112]
  add x11, x10, x2
  cmp x11, #136, lsl #12
  b.hi Lfail
  str x11, [x20, #112]
  mov x0, x1
  add x1, sp, #400, lsl #12
  add x1, x1, #224
  add x1, x1, x10
  b Lpack_copy
Lpack_write:
  cmp x28, #6
  b.eq Lpack_buffer
  mov x27, #1
Lpack_write_fd:
  mov x25, x1
  mov x26, x2
Lpack_write_loop:
  cbz x26, Lreturn
  mov x0, x27
  mov x1, x25
  mov x2, x26
  mov x16, #4
  svc #0x80
  b.cs Lpack_write_failed
  cbz x0, Lpack_write_failed
  cmp x0, x26
  b.hi Lpack_write_failed
  add x25, x25, x0
  sub x26, x26, x0
  b Lpack_write_loop
Lpack_write_failed:
  cmp x28, #7
  b.eq Lstage_image_fail
  b Lfail
Lpackage_flag:
  .asciz "package-machine"
  .p2align 2

// One bounded checked package and export name in; signature and machine
// bytes out. Keep the package and per-function state in separate slots.
Lemit_disk:
  add x20, sp, #96, lsl #12
  ldr x0, [x27, #16]
  bl Lopen_regular_file
  str x27, [x20, #120]
Lemit_machine:
  ldr x9, Larity
  cmp x9, #5
  b.ne Lfail
  add x20, sp, #96, lsl #12
  add x1, x20, #128
  mov x2, #8
  bl Lread_exact
  ldr w22, [x20, #128]
  ldrb w23, [x20, #132]
  ldrb w24, [x20, #133]
  cmp w22, #20
  b.lo Lfail
  mov w9, #65534
  cmp w22, w9
  b.hi Lfail
  sub w9, w23, #1
  cmp w9, #127
  b.hi Lfail
  cmp w24, #1
  b.hi Lfail
  ldrh w9, [x20, #134]
  cmp w9, #254
  b.hi Lfail
  str x9, [x20, #80]
  add x9, sp, #32, lsl #12
  add x9, x9, #32
  str x23, [x9]
  add x1, x9, #8
  mov x2, x23
  bl Lread_exact
  cmp x28, #9
  b.ne Lemit_root_slot
  add x1, x20, #136
  mov x2, #8
  bl Lread_exact
Lemit_root_slot:
  add x9, sp, #16, lsl #12
  add x9, x9, #16
  str x22, [x9]
  add x1, x9, #8
  mov x2, x22
  cmp x28, #9
  b.ne Lemit_read_main
  // Read the directory then seek to the entry before preparing emission.
  ldr w23, [x20, #136]
  cmp w23, #20
  b.lo Lfail
  cmp w23, w22
  b.hs Lfail
  mov x2, x23
  ldr x0, [x20, #120]
  bl Lread_exact_fd
  ldr w1, [x20, #140]
  cmp w1, w23
  b.ls Lfail
  ldr x0, [x20, #120]
  bl Lseek_file
  mov x1, x25
  sub x2, x22, x23
  ldr x0, [x20, #120]
  bl Lread_exact_fd
  mov x1, x23
  ldr x0, [x20, #120]
  bl Lseek_file
  ldrb w23, [x20, #132]
  b Lemit_root_ready
Lemit_read_main:
  bl Lread_exact
Lemit_root_ready:
  ldr x9, [x20, #80]
  cbnz x9, Lemit_store_root
  cmp x28, #9
  b.eq Lfail
  add x1, x20, #136
  bl Lrequire_eof
  b Lemit_prepare
// File mode takes an ordinary raw link package and an export name.
Lemit_file:
  ldr x9, Larity
  cmp x9, #5
  b.ne Lfail
  add x20, sp, #96, lsl #12
  strb w26, [x20, #133]
  str x25, [x20, #120]
  str xzr, [x20, #80]
  mov x24, #0
  cmp x28, #8
  b.eq Lemit_file_path
  ldr x10, [x27, #24]
  add x9, sp, #32, lsl #12
  add x9, x9, #32
  mov x23, #0
Lemit_file_name:
  ldrb w11, [x10, x23]
  cbz w11, Lemit_file_open
  cmp x23, #128
  b.hs Lfail
  add x12, x9, #8
  strb w11, [x12, x23]
  add x23, x23, #1
  b Lemit_file_name
Lemit_file_open:
  cbz x23, Lfail
  str x23, [x9]
Lemit_file_path:
  ldr x0, [x27, #16]
  bl Lopen_regular_file
  mov x21, x9
  cmp x28, #8
  b.ne Lemit_whole_file
  add x1, x20, #128
  mov x2, #9
  bl Lread_exact
  ldr x1, [x20, #128]
  cmp x1, x21
  b.hs Lfail
  ldrb w9, [x20, #136]
  cmp w9, #5
  b.eq Lscan_seek
  sub w9, w9, #2
  cmp w9, #1
  b.hi Lfail
Lscan_seek:
  mov x0, x27
  bl Lseek_file
  mov x21, #65533
  ldrb w9, [x20, #136]
  cmp w9, #5
  b.ne Lemit_file_buffer
  add x1, x20, #138
  mov x2, #4
  bl Lread_exact
  ldrh w21, [x20, #138]
  cbz w21, Lfail
  mov w9, #65533
  cmp w21, w9
  b.hi Lfail
  ldrh w2, [x20, #140]
  cbz w2, Lfail
  cmp w2, #4, lsl #12
  b.hi Lfail
  add x1, sp, #48, lsl #12
  add x1, x1, #48
  str x2, [x1], #8
  bl Lread_exact
  b Lemit_file_buffer
Lemit_whole_file:
  mov x21, #65535
Lemit_file_buffer:
  add x19, sp, #16, lsl #12
  add x19, x19, #16
  mov x22, #0
Lemit_file_read:
  sub x2, x21, x22
  add x1, x19, #8
  add x1, x1, x22
  mov x0, x27
  mov x16, #3
  svc #0x80
  b.cs Lfail
  cbz x0, Lemit_file_end
  add x22, x22, x0
  cmp x22, x21
  b.lo Lemit_file_read
  cmp x28, #8
  b.ne Lfail
Lemit_file_end:
  cmp x28, #8
  b.eq Lscan_file_window
  cmp x22, #20
  b.lo Lfail
  str x22, [x19]
  bl Lclose_file
  b Lemit_prepare
Lscan_file_window:
  str x22, [x19]
  bl Lclose_file
  add x9, sp, #32, lsl #12
  add x9, x9, #32
  mov x10, #1
  str x10, [x9]
  ldrb w10, [x20, #136]
  strb w10, [x9, #8]
  cmp w10, #5
  b.eq Lscan_args_ready
  add x9, sp, #48, lsl #12
  str xzr, [x9, #48]
Lscan_args_ready:
  add x9, sp, #64, lsl #12
  str xzr, [x9, #64]
  mov w9, #22
  bl Lemit_call
  cbz x21, Lfail
  add x1, x19, #8
  mov x2, x21
  bl Lpack_write
  b Lsuccess
Lemit_store_root:
  // Save the tables and main body in a separate read-only argument slot.
  add x0, sp, #16, lsl #12
  add x0, x0, #16
  add x1, sp, #64, lsl #12
  add x1, x1, #64
  add x2, x22, #8
  bl Lpack_copy
Lemit_prepare:
  add x9, sp, #48, lsl #12
  add x9, x9, #48
  str xzr, [x9]
  add x9, sp, #64, lsl #12
  add x9, x9, #64
  ldr x10, [x20, #80]
  cbnz x10, Lemit_prepare_state
  str xzr, [x9]
Lemit_prepare_state:
  str xzr, [x20, #8]
  str xzr, [x20, #32]
  mov w9, #17
  bl Lemit_call
  cmp x21, #3
  b.lo Lfail
  cmp x21, #11
  b.hi Lfail
  ldrb w22, [x19, #8]
  ldrb w23, [x19, #9]
  sub w9, w22, #1
  cmp w9, #253
  b.hi Lfail
  cbz w23, Lfail
  cmp w23, w22
  b.hi Lfail
  ldr x9, [x20, #80]
  cbz x9, Lemit_count_ok
  cmp x9, x22
  b.ne Lfail
Lemit_count_ok:
  str x22, [x20, #16]
  ldrb w24, [x20, #133]
  mov w9, #5
  orr w9, w9, w23, lsl #8
  orr w9, w9, w24, lsl #16
  str w9, [x20, #24]
  sub x23, x21, #2
  strb w23, [x20, #144]
  add x0, x19, #10
  add x1, x20, #145
  mov x2, x23
  bl Lpack_copy
  add x9, sp, #32, lsl #12
  add x9, x9, #32
  str x23, [x9]
  add x0, x20, #145
  add x1, x9, #8
  mov x2, x23
  bl Lpack_copy
  ldr x9, [x20, #80]
  cbz x9, Lemit_next
  ldr w9, [x20, #24]
  bic w9, w9, #255
  bl Lemit_call
  ldr x9, [x20, #16]
  add x9, x9, #2
  cmp x21, x9
  b.ne Lfail
  ldrh w9, [x19, #8]
  strh w9, [x20, #96]
  add x0, x19, #8
  add x1, sp, #32, lsl #12
  add x1, x1, #32
  str x21, [x1], #8
  mov x2, x21
  bl Lpack_copy
  add x9, sp, #48, lsl #12
  add x9, x9, #48
  mov x10, #3
  str x10, [x9]
  strb wzr, [x9, #10]
Lemit_next:
  ldr x9, [x20, #80]
  cbnz x9, Lemit_window
  ldr w9, [x20, #24]
  b Lemit_fragment_call
Lemit_window:
  ldr x9, [x20, #8]
  ldr x10, [x20, #16]
  cmp x9, x10
  b.eq Lemit_window_prefix
  add x1, x20, #136
  mov x2, #4
  bl Lread_exact
  ldr w22, [x20, #136]
  cbz w22, Lfail
  mov w9, #65533
  cmp w22, w9
  b.hi Lfail
  add x9, x22, #1
  str x9, [x20, #88]
  add x1, sp, #16, lsl #12
  add x1, x1, #16
  str x9, [x1]
  strb wzr, [x1, #8]
  add x1, x1, #9
  mov x2, x22
  cmp x28, #9
  b.ne Lemit_body_pipe
  ldr x0, [x20, #120]
  bl Lread_exact_fd
  b Lemit_body_ready
Lemit_body_pipe:
  bl Lread_exact
Lemit_body_ready:
  add x9, sp, #48, lsl #12
  add x9, x9, #48
  mov w10, #256
  strh w10, [x9, #8]
  mov w9, #25
Lemit_fragment_call:
  bl Lemit_call
  cmp x21, #6
  b.lo Lfail
  ldrb w22, [x19, #8]
  ldrb w9, [x19, #9]
  orr w22, w9, w22, lsl #8
  sub x23, x21, #2
  cmp x22, x23
  b.hs Lfail
  sub x23, x23, x22
  cmp x23, #4
  b.lo Lfail
  tst x23, #3
  b.ne Lfail
  ldr x24, [x20, #32]
  add x9, x24, x23
  cmp x9, #128, lsl #12
  b.hi Lfail
  ldr x27, [x20, #8]
  ldr x10, [x20, #16]
  cbz x22, Lemit_prefix
  cmp x27, x10
  b.hs Lfail
  add x27, x27, #1
  lsl x11, x27, #1
  add x11, x11, #3
  cmp x22, x11
  b.ne Lfail
  ldrb w11, [x19, #12]
  cmp w11, w27
  b.ne Lfail
  ldr x10, [x20, #80]
  cbz x10, Lemit_fragment_checked
  ldrb w10, [x19, #10]
  ldrb w11, [x19, #11]
  orr w10, w11, w10, lsl #8
  ldr x11, [x20, #88]
  cmp x10, x11
  b.ne Lfail
Lemit_fragment_checked:
  str x27, [x20, #8]
  str x9, [x20, #32]
  add x11, sp, #48, lsl #12
  add x11, x11, #48
  str x22, [x11]
  add x0, x19, #10
  add x1, x11, #8
  mov x2, x22
  bl Lpack_copy
  add x0, x19, #10
  add x0, x0, x22
  add x1, sp, #144, lsl #12
  add x1, x1, #224
  add x1, x1, x24
  mov x2, x23
  bl Lpack_copy
  b Lemit_next
Lemit_window_prefix:
  cmp x28, #9
  b.ne Lemit_window_eof
  ldr x27, [x20, #120]
  bl Lclose_file
Lemit_window_eof:
  // Finish with the saved tables and root body, not the final function.
  add x1, x20, #136
  bl Lrequire_eof
  add x0, sp, #64, lsl #12
  add x0, x0, #64
  ldr x2, [x0]
  add x2, x2, #8
  add x1, sp, #16, lsl #12
  add x1, x1, #16
  bl Lpack_copy
  add x0, sp, #48, lsl #12
  add x0, x0, #48
  ldrh w9, [x20, #96]
  strh w9, [x0, #8]
  ldr x2, [x0]
  add x2, x2, #8
  add x1, sp, #32, lsl #12
  add x1, x1, #32
  bl Lpack_copy
  add x0, x20, #145
  ldrb w2, [x20, #144]
  add x1, sp, #48, lsl #12
  add x1, x1, #48
  str x2, [x1], #8
  bl Lpack_copy
  ldr w9, [x20, #24]
  bic w9, w9, #255
  orr w9, w9, #4
  bl Lemit_call
  cmp x21, #4
  b.lo Lfail
  tst x21, #3
  b.ne Lfail
  ldr x24, [x20, #32]
  add x9, x24, x21
  cmp x9, #128, lsl #12
  b.hi Lfail
  mov x23, x21
  mov x22, #8
  b Lemit_write
Lemit_prefix:
  cmp x27, x10
  b.ne Lfail
  mov x22, #10
Lemit_write:
  cmp x28, #6
  b.eq Lemit_package
  ldrb w2, [x20, #144]
  add x2, x2, #1
  add x1, x20, #144
  bl Lpack_write
  add x1, x19, x22
  mov x2, x23
  bl Lpack_write
  add x1, sp, #144, lsl #12
  add x1, x1, #224
  mov x2, x24
  bl Lpack_write
  b Lsuccess
// Assemble a supported Bytes-only export using the existing packager.
Lemit_package:
  ldrb w10, [x20, #144]
  sub w10, w10, #1
  sub w11, w10, #1
  cmp w11, #7
  b.hi Lfail
  add x11, x20, #145
  mov w12, w10
Lemit_package_signature:
  ldrb w9, [x11], #1
  cmp w9, #2
  b.ne Lfail
  subs w12, w12, #1
  b.pl Lemit_package_signature
  add x0, x19, x22
  add x1, sp, #272, lsl #12
  add x1, x1, #224
  mov x2, x23
  bl Lpack_copy
  add x0, sp, #144, lsl #12
  add x0, x0, #224
  mov x2, x24
  bl Lpack_copy
  stp xzr, xzr, [x20, #104]
  add x9, x23, x24
  b Lpack_begin
Lemit_call:
  mov x11, #1
  b Lnative_call
Lemit_arena_flag:
  .asciz "--arena"
Lemit_executable_flag:
  .asciz "emit-executable"
Lscan_window_flag:
  .asciz "scan-linked-window"
Lemit_disk_flag:
  .asciz "emit-machine-windows"
Lemit_machine_flag:
  .asciz "emit-machine"
  .p2align 2

Lsession_flag:
  .asciz "session"
.p2align 3
  .ascii "BINASR15"
Larity:
  .quad 0
Lbody:
