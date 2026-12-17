// Reference for executable_filter_prefix in macho_header.bina.
// Build-time reference only; the generated executable uses no assembler.
// Stack: input length/data, one-byte overflow probe, argument pointer, output.
.text
.p2align 2
_start:
  sub sp, sp, #32, lsl #12
  sub sp, sp, #48
  mov x19, sp
  add x20, x19, #16, lsl #12
  add x20, x20, #32
  mov x21, #0
Lread:
  mov x22, #1
  lsl x22, x22, #16
  sub x22, x22, x21
  cbnz x22, Lmore
  mov x22, #1
Lmore:
  add x1, x19, #8
  add x1, x1, x21
  mov x0, #0
  mov x2, x22
  mov x16, #3
  svc #0x80
  b.cs Lfail
  cbz x0, Lrun
  cmp x0, x22
  b.hi Lfail
  add x21, x21, x0
  cmp x21, #16, lsl #12
  b.hi Lfail
  b Lread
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
Lbody:
