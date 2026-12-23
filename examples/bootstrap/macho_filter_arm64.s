// Reference for executable_filter_prefix in macho_header.bina.
// Build-time reference only; the generated executable uses no assembler.
// Optional argv[1] is a regular source file. Without it, read stdin.
// Stack: input length/data, one-byte overflow probe, argument pointer, output.
.text
.p2align 2
_start:
  mov x27, #0
  mov w9, w0
  cmp w9, #1
  b.eq Lstdin
  mov x28, #0
  cmp w9, #2
  b.eq Lsource
  cmp w9, #3
  b.ne Lhandoff
  ldr x28, [x1, #16]
Lsource:
  ldr x0, [x1, #8]
  mov x1, #4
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
  ldrh w9, [sp, #4]
  add sp, sp, #160
  and w9, w9, #0xf000
  cmp w9, #8, lsl #12
  b.ne Lfail
  b Linput
Lstdin:
  mov x28, #0
Linput:
  sub sp, sp, #16
  str x28, [sp]
  sub sp, sp, #32, lsl #12
  sub sp, sp, #48
  mov x19, sp
  add x20, x19, #16, lsl #12
  add x20, x20, #32
  add x19, x19, #8
  mov x22, #1
  movk x22, #1, lsl #16
  bl Lread_bounded
  sub x19, x19, #8
Lrun:
  str x21, [x19]
  sub x2, x20, #16
  str x19, [x2]
  mov x0, x20
  mov x1, #8
  movk x1, #1, lsl #16
  bl Lbody
  cbnz w0, Lfail
  add x20, sp, #16, lsl #12
  add x20, x20, #32
  ldr x21, [x20]
  cmp x21, #16, lsl #12
  b.hi Lfail
  add x19, x20, #8
  add x28, sp, #32, lsl #12
  ldr x28, [x28, #48]
  mov x27, #1
  cbz x28, Lwrite
  cbz x21, Lfail
  mov x2, #384
Lopen_output:
  mov x0, x28
  mov x1, #2561
  mov x16, #5
  svc #0x80
  b.cs Lfail
  mov x27, x0
Lwrite:
  cbz x21, Ldone
  mov x0, x27
  mov x1, x19
  mov x2, x21
  mov x16, #4
  svc #0x80
  b.cs Lwrite_fail
  cbz x0, Lwrite_fail
  cmp x0, x21
  b.hi Lwrite_fail
  add x19, x19, x0
  sub x21, x21, x0
  b Lwrite
Ldone:
  cbz x28, Lsuccess
  mov x0, x27
  mov x16, #6
  svc #0x80
  b.cs Lwrite_fail
Lsuccess:
  mov x0, #0
  b Lexit
Lwrite_fail:
  cbz x28, Lfail
  mov x0, x28
  mov x16, #10
  svc #0x80
Lfail:
  mov x0, #125
Lexit:
  mov x16, #1
  svc #0x80
  brk #0
Lhandoff:
  // Replace this process with the explicitly trusted next compiler.
  // The child receives only its executable path and one source path.
  mov w14, w9
  cmp w9, #4
  b.lo Lfail
  cmp w9, #131
  b.hi Lfail
Ldispatch:
  ldr x9, [x1, #8]
  ldrb w11, [x9]
  cmp w11, #119
  adr x10, Lraw_flag
  mov w13, #1
  b.eq Lflag
  cmp w11, #112
  adr x10, Lpublish_flag
  mov w13, #2
  b.eq Lflag
  cmp w11, #114
  adr x10, Lrun_flag
  mov w13, #4
  b.eq Lflag
  cmp w11, #108
  adr x10, Lfile_batch_flag
  mov w13, #8
  b.eq Lflag
  adr x10, Lhandoff_flag
  mov w13, #0
Lflag:
  ldrb w11, [x9], #1
  ldrb w12, [x10], #1
  cmp w11, w12
  b.ne Lfail
  cbnz w12, Lflag
  tbnz w13, #3, Lfile_batch
  tbnz w13, #2, Lspawn
  cmp w14, #4
  b.ne Lfail
  tbnz w13, #1, Lpublish
  cbnz w13, Lraw
  add x1, x1, #16
  ldr x0, [x1]
  sub sp, sp, #16
  stp xzr, xzr, [sp]
  mov x2, sp
  mov x16, #59
  svc #0x80
  b Lfail
Lfile_batch:
  cmp w14, #4
  b.ne Lfail
  ldr x20, [x1, #16]
  ldr x0, [x1, #24]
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
  ldrh w9, [sp, #4]
  add sp, sp, #160
  and w9, w9, #0xf000
  cmp w9, #8, lsl #12
  b.ne Lfail
  sub sp, sp, #16, lsl #12
  sub sp, sp, #1040
  mov x19, sp
  mov x22, #1
  movk x22, #1, lsl #16
  bl Lread_bounded
  mov x0, x27
  mov x16, #6
  svc #0x80
  b.cs Lfail
  cmp x21, #3
  b.lo Lfail
  add x24, x19, x21
  ldrb w23, [x19]
  cbz w23, Lfail
  cmp w23, #64
  b.hi Lfail
  lsl w21, w23, #1
  add x9, x19, #1
  add x19, sp, #16, lsl #12
  add x19, x19, #16
  mov x11, #0
Lfile_batch_path:
  cmp x9, x24
  b.hs Lfail
  ldrb w12, [x9]
  cmp w12, #47
  b.ne Lfail
  str x9, [x19, x11, lsl #3]
Lfile_batch_scan:
  cmp x9, x24
  b.hs Lfail
  ldrb w12, [x9], #1
  cbnz w12, Lfile_batch_scan
  add x11, x11, #1
  cmp x11, x21
  b.lo Lfile_batch_path
  cmp x9, x24
  b.ne Lfail
  sub sp, sp, #64
  str xzr, [sp, #16]
  b Lspawn_one
Lspawn:
  // One source in stdout mode, or up to 64 source/output pairs.
  sub w21, w14, #3
  cmp w21, #1
  b.eq Lbatch_setup
  tbnz w21, #0, Lfail
Lbatch_setup:
  ldr x20, [x1, #16]
  add x19, x1, #24
  sub sp, sp, #64
  str xzr, [sp, #16]
Lspawn_one:
  ldp x9, x10, [x19]
  stp x20, x9, [sp, #32]
  stp x10, xzr, [sp, #48]
  mov x0, sp
  mov x1, x20
  mov x2, #0
  add x3, sp, #32
  add x4, sp, #16
  mov x16, #244
  svc #0x80
  b.cs Lfail
Lwait:
  ldr w0, [sp]
  add x1, sp, #4
  mov x2, #0
  mov x3, #0
  mov x16, #7
  svc #0x80
  b.cc Lwait_status
  cmp w0, #4
  b.eq Lwait
  b Lfail
Lwait_status:
  ldr w0, [sp, #4]
  tst w0, #0x7f
  b.ne Lfail
  ubfx w0, w0, #8, #8
  cbnz w0, Lexit
  cmp w21, #2
  b.ls Lexit
  sub w21, w21, #2
  add x19, x19, #16
  b Lspawn_one
Lpublish:
  // renameatx_np(AT_FDCWD, staged, AT_FDCWD, output, RENAME_EXCL).
  ldr x3, [x1, #24]
  ldr x1, [x1, #16]
  mov x0, #-2
  mov x2, x0
  mov x4, #4
  mov x16, #488
  svc #0x80
  b.cc Lsuccess
  b Lfail
Lraw:
  ldr x9, [x1, #16]
  ldrb w24, [x9]
  cmp w24, #112
  b.ne Lraw_setup
  ldrb w9, [x9, #1]
  cbnz w9, Lfail
Lraw_setup:
  ldr x28, [x1, #24]
  sub sp, sp, #257, lsl #12
  mov x19, sp
  mov x22, #1
  movk x22, #16, lsl #16
  bl Lread_bounded
  cmp w24, #112
  b.eq Lraw_package
  cmp x21, #4
  b.lo Lfail
  ldr w9, [x19]
  mov w10, #0xfacf
  movk w10, #0xfeed, lsl #16
  cmp w9, w10
  b.ne Lfail
  mov x2, #448
  b Lopen_output
Lraw_package:
  cmp x21, #20
  b.lo Lfail
  ldr x9, [x19]
  adr x10, Lpackage_magic
  ldr x10, [x10]
  cmp x9, x10
  b.ne Lfail
  mov x2, #384
  b Lopen_output
// x22 is the payload limit plus one overflow-probe byte.
Lread_bounded:
  mov x21, #0
Lread_more:
  mov x0, x27
  add x1, x19, x21
  sub x2, x22, x21
  mov x16, #3
  svc #0x80
  b.cs Lfail
  cbz x0, Lread_done
  cmp x0, x2
  b.hi Lfail
  add x21, x21, x0
  cmp x21, x22
  b.hs Lfail
  b Lread_more
Lread_done:
  ret
Lraw_flag:
  .asciz "write-executable"
  .byte 0, 0
  .p2align 2
Lhandoff_flag:
  .asciz "--handoff-compiler"
  .p2align 2
Lpublish_flag:
  .asciz "publish-pair"
  .p2align 2
Lrun_flag:
  .asciz "run-compiler"
  .p2align 2
Lfile_batch_flag:
  .asciz "load-compiler-plan"
  .p2align 2
Lpackage_magic:
  .ascii "BINAIR01"
  .ascii "BINAWR06"
Lbody:
