== vertex: position ==
clause_0:
ds(0) nbb ncph 
{
    *NOP t0
    +U16_TO_U32 r0:t1, r61
    *IMUL.i32 t0, t1, 0x0000aaab /* 0.000000 */
    +NOP t1
    *U16_TO_U32 t0, t0.h1
    +U16_TO_U32 r2:t1, r61.h1
    *IMUL.i32 t0, t1, 0x0000aaab /* 0.000000 */
    +IADD.s32 r1:t1, t, t0
    *NOP t0
    +U16_TO_U32 r3:t1, t1
    *IMUL.i32 t0, r0, 0x0000aaaa /* 0.000000 */
    +U16_TO_U32 r1:t1, r1.h1
    *NOP t0
    +IADD.s32 r0:t1, t0, r3
}

clause_6:
ds(0) nbb ncph next_load dwb(0) 
{
    *U16_TO_U32 t0, r0.h1
    +IADD.s32 t1, t, r1
    *IMUL.i32 t0, r2, 0x0000aaaa /* 0.000000 */
    +IADD.s32 t1, t, t1
    *RSHIFT_OR.i32 r0:t0, t1, #0, 0x00000002 /* 0.000000 */
    +U16_TO_U32 t1, t
    *IMUL.i32 t0, t1, 0x000000a0 /* 0.000000 */
    +NOP t1
    *NOP t0
    +U16_TO_U32 r2:t1, t0.h1
    *NOP t0
    +U16_TO_U32 r3:t1, r0.h1
    *IMUL.i32 t0, r0, 0x00000006 /* 0.000000 */
    +ISUB.s32 r1:t1, r61, t
    *IMUL.i32 t0, r3, 0x000000a0 /* 0.000000 */
    +IADD.s32 r2:t1, t, r2
}

clause_13:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq r3:t1, r1, 0x00000001 /* 0.000000 */
    *U16_TO_U32 t0, r2.h1
    +ICMP.i32.m1.eq r4:t1, r1, 0x00000004 /* 0.000000 */
    *IMUL.i32 t0, r0, 0x000000a0 /* 0.000000 */
    +IADD.s32 r2:t1, 0x00000000 /* 0.000000 */, t0
    *NOP t0
    +IADD.s32 r0:t1, u0.w0, t0
    *NOP t0
    +IADD.s32 r2:t1, u0.w1, r2
    *CSEL.i32.eq r3:t0, r3, #0, r4, r3
    +ICMP.u32.gt t1, u0.w0, r0
    *NOP t0
    +IADD.s32 r2:t1, t1, r2
    *NOP t0
    +LOAD.i128 t1, r0, t1, @r5
}

clause_20:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq r4:t1, r1, 0x00000005 /* 0.000000 */
    *CSEL.i32.eq t0, r3, #0, t1, r3
    +MUX.i32 t1, 0x00000000 /* 0.000000 */, 0x3f800000 /* 1.000000 */, t
    *FMA.f32 r3:t0, r7, t1, r5
    +NOP t1
    *NOP t0
    +ICMP.i32.m1.eq r5:t1, r1, 0x00000002 /* 0.000000 */
}

clause_24:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r1, 0x00000003 /* 0.000000 */
    *NOP t0
    +MUX.i32 t1, t1, r5, r5
    *CSEL.i32.eq t0, t1, #0, r4, t1
    +MUX.i32 t1, 0x00000000 /* 0.000000 */, 0x3f800000 /* 1.000000 */, t
    *FMA.f32 r1:t0, r8, t1, r6
    +NOP t1
    *NOP t0
    +IADD.s32 r4:t1, r0, 0x00000020 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r0, t1
    *NOP t0
    +IADD.s32 t1, t1, r2
    *NOP t0
    +LOAD.i64 t1, r4, t1, @r6
}

clause_31:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r5:t1, r0, 0x00000010 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r0, t1
    *NOP t0
    +IADD.s32 t1, t1, r2
    *NOP t0
    +LOAD.i128 t1, r5, t1, @r8
}

clause_35:
ds(0) nbb ncph 
{
    *FMA.f32 r0:t0, r9, r3, r7
    +NOP t1
    *FMA.f32 r2:t0, r8, r3, r6
    +NOP t1
    *FMA.f32 r0:t0, r11, r1, r0
    +NOP t1
}

clause_38:
ds(0) nbb ncph next_store dwb(0) 
{
    *FMA.f32 r1:t0, r10, r1, r2
    +NOP t1
    *MOV.i32 t0, #0
    +ICMP.i32.m1.ne r2:t1, u2.w0, t
    *FADD.f32 t0, u1.w1, r0.neg
    +MUX.i32 r0:t1, r0, t, t1
    *FADD.f32 t0, u1.w0, r1.neg
    +MUX.i32 r1:t1, r1, t, r2
    *FADD.f32 t0, r0, r0
    +FRCP.f32 t1, u1.w1
    *FMA.f32 r0:t0, t0, t1, 0xbf800000 /* -1.000000 */
    +NOP t1
    *FADD.f32 t0, r1, r1
    +FRCP.f32 t1, u1.w0
    *FMA.f32 r1:t0, t0, t1, 0xbf800000 /* -1.000000 */
    +NOP t1
}

clause_44:
ds(0) eos store 
{
    *NOP t0
    +MOV.i32 t1, u5.w0
    *FMA.f32 r0:t0, r0, u3.w1, t1
    +NOP t1
    *NOP t0
    +MOV.i32 t1, u4.w1
    *FMA.f32 r1:t0, r1, u3.w0, t1
    +NOP t1
    *NOP t0
    +MOV.i32 r2:t1, 0x3f800000 /* 1.000000 */
    *MOV.i32 r3:t0, r1
    +MOV.i32 r4:t1, r0
    *MOV.i32 r5:t0, u5.w1
    +MOV.i32 r6:t1, r2
    *NOP t0
    +ST_CVT.v4 t1, r58, r59, 0x0105e000 /* 0.000000 */, @r3
}


== vertex: varyings ==
clause_0:
ds(0) nbb ncph 
{
    *NOP t0
    +U16_TO_U32 r0:t1, r61
    *IMUL.i32 t0, t1, 0x0000aaab /* 0.000000 */
    +NOP t1
    *U16_TO_U32 t0, t0.h1
    +U16_TO_U32 r2:t1, r61.h1
    *IMUL.i32 t0, t1, 0x0000aaab /* 0.000000 */
    +IADD.s32 r1:t1, t, t0
    *NOP t0
    +U16_TO_U32 r3:t1, t1
    *IMUL.i32 t0, r0, 0x0000aaaa /* 0.000000 */
    +U16_TO_U32 r1:t1, r1.h1
    *NOP t0
    +IADD.s32 r0:t1, t0, r3
}

clause_6:
ds(0) nbb ncph next_load dwb(0) 
{
    *U16_TO_U32 t0, r0.h1
    +IADD.s32 t1, t, r1
    *IMUL.i32 t0, r2, 0x0000aaaa /* 0.000000 */
    +IADD.s32 t1, t, t1
    *RSHIFT_OR.i32 r0:t0, t1, #0, 0x00000002 /* 0.000000 */
    +U16_TO_U32 t1, t
    *IMUL.i32 t0, t1, 0x000000a0 /* 0.000000 */
    +NOP t1
    *U16_TO_U32 t0, t0.h1
    +U16_TO_U32 t1, r0.h1
    *IMUL.i32 t0, t1, 0x000000a0 /* 0.000000 */
    +IADD.s32 r1:t1, t, t0
    *IMUL.i32 t0, r0, 0x00000006 /* 0.000000 */
    +ISUB.s32 r2:t1, r61, t
    *NOP t0
    +ICMP.i32.m1.eq r3:t1, t1, 0x00000002 /* 0.000000 */
}

clause_13:
ds(0) nbb load ncph next_attr dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r2, 0x00000003 /* 0.000000 */
    *CSEL.i32.eq r3:t0, r3, #0, t1, r3
    +U16_TO_U32 t1, r1.h1
    *IMUL.i32 t0, r0, 0x000000a0 /* 0.000000 */
    +IADD.s32 r1:t1, 0x00000000 /* 0.000000 */, t1
    *NOP t0
    +IADD.s32 r4:t1, u0.w0, t0
    *NOP t0
    +IADD.s32 r1:t1, u0.w1, r1
    *NOP t0
    +ICMP.u32.gt t1, u0.w0, r4
    *NOP t0
    +IADD.s32 t1, t1, r1
    *NOP t0
    +LOAD.i128 t1, r4, t1, @r6
}

clause_20:
ds(0) nbb attr ncph next_store dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq r5:t1, r2, 0x00000005 /* 0.000000 */
    *CSEL.i32.eq t0, r3, #0, t1, r3
    +MUX.i32 t1, 0x00000000 /* 0.000000 */, 0x3f800000 /* 1.000000 */, t
    *FMA.f32 r1:t0, r9, t1, r7
    +NOP t1
    *NOP t0
    +ICMP.i32.m1.eq r3:t1, r2, 0x00000001 /* 0.000000 */
    *NOP t0
    +ICMP.i32.m1.eq t1, r2, 0x00000004 /* 0.000000 */
    *CSEL.i32.eq t0, r3, #0, t1, r3
    +MUX.i32 r2:t1, r5, t, t
    *NOP t0
    +LEA_ATTR_IMM.f32 t1, r61, r62, attribute_index:1, @r3
}

clause_27:
ds(0) nbb store ncph next_attr 
{
    *NOP t0
    +MUX.i32 t1, 0x00000000 /* 0.000000 */, 0x3f800000 /* 1.000000 */, r2
    *FMA.f32 t0, r8, t1, r6
    +MOV.i32 r6:t1, t
    *NOP t0
    +MOV.i32 r7:t1, r1
    *NOP t0
    +ST_CVT.v2 t1, r3, r4, r5, @r6
}

clause_31:
ds(0) nbb attr ncph next_store dwb(0) 
{
    *NOP t0
    +LEA_ATTR_IMM.u32 t1, r61, r62, attribute_index:2, @r1
}

clause_32:
ds(0) eos store 
{
    *NOP t0
    +ST_CVT t1, r1, r2, r3, @r0
}


== fragment ==
clause_0:
ds(0) nbb vary ncph dwb(0) 
{
    *NOP t0
    +LD_VAR_FLAT_IMM.u32 t1, index:1, @r2
}

clause_1:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +U16_TO_U32 t1, r2
    *IMUL.i32 t0, t1, 0x000000a0 /* 0.000000 */
    +NOP t1
    *U16_TO_U32 t0, t0.h1
    +U16_TO_U32 t1, r2.h1
    *IMUL.i32 t0, t1, 0x000000a0 /* 0.000000 */
    +IADD.s32 t1, t, t0
    *IMUL.i32 r2:t0, r2, 0x000000a0 /* 0.000000 */
    +U16_TO_U32 t1, t1.h1
    *NOP t0
    +IADD.s32 r3:t1, #0.x, t1
}

clause_6:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r2:t1, u0.w0, r2
    *NOP t0
    +IADD.s32 r3:t1, u0.w1, r3
    *NOP t0
    +ICMP.u32.gt t1, u0.w0, r2
    *NOP t0
    +IADD.s32 r3:t1, t1, r3
    *NOP t0
    +IADD.s32 r4:t1, r2, 0x00000028 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r4, t1, @r4
}

clause_12:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r4, #0.x
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_106
}

clause_15:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r5:t1, r2, 0x00000030 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r5, t1, @r5
}

clause_19:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r9:t1, r2, 0x00000040 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i64 t1, r9, t1, @r9
}

clause_23:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FADD.f32 r5:t1, r0, r5.neg
    *NOP t0
    +FADD.f32 t1, r1, r6.neg
    *NOP t0
    +FADD.f32 r6:t1, t1.abs, r8.neg
    *FADD.f32 t0, r5.abs, r7.neg
    +FADD.f32 r5:t1, t, r9
    *FADD.f32 r6:t0, r6, r9
    +FADD.f32.clamp_0_inf t1, t, #0.x.neg
    *FMA.f32 t0, t1, t1, #0.neg
    +FADD.f32.clamp_0_inf t1, r5, #0.x.neg
    *FMA.f32 r7:t0, t1, t1, t0
    +NOP t1
}

clause_28:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +FMAX.f32 r5:t1, r5, r6
    *NOP t0
    +FRSQ.f32 t1, r7
    *NOP t0
    +FRCP.f32 r6:t1, t1
    *NOP t0
    +FMIN.f32 t1, r5, #0.x
    *FADD.f32 r5:t0, r6, t1
    +IADD.s32 r6:t1, r2, 0x0000002c /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r6, t1, @r6
}

clause_34:
ds(0) nbb r_uncond ncph next_load dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r6, #0.x
    *FADD.f32 r5:t0, r5, r9.neg
    +BRANCHZ.i16.eq t1, t1.h0, clause_42
}

clause_37:
ds(0) nbb r_uncond load dwb(0) 
{
    *NOP t0
    +IADD.s32 r6:t1, r2, 0x00000050 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r6, t1, @r6
    *NOP t0
    +JUMP t1, clause_83
}

clause_42:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r7:t1, r2, 0x00000070 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r7, t1, @r11
}

clause_46:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r8:t1, r14, r12.neg
    *FADD.f32 r7:t0, r13, r11.neg
    +FADD.f32 r9:t1, r0, r11.neg
    *NOP t0
    +FADD.f32 r11:t1, r1, r12.neg
}

clause_49:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 t0, r11, r8, #0.neg
    +NOP t1
    *FMA.f32 r12:t0, r9, r7, t0
    +NOP t1
    *FMA.f32 t0, r8, r8, #0.neg
    +NOP t1
    *FMA.f32 t0, r7, r7, t0
    +NOP t1
    *FMA.f32 t0, r11, r11, #0.neg
    +FMAX.f32 t1, t0, 0x358637bd /* 0.000001 */
    *FMA.f32 t0, r9, r9, t0
    +FRCP.f32 r7:t1, t1
    *NOP t0
    +FRSQ.f32 t1, t0
    *NOP t0
    +FRCP.f32 r8:t1, t1
}

clause_55:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +FMAX.f32 t1, r13, 0x358637bd /* 0.000001 */
    *FMA.f32 r7:t0, r12, r7, #0.neg
    +FRCP.f32 t1, t1
    *FMA.f32 t0, r8, t1, #0.neg
    +ICMP.i32.m1.eq t1, r6, 0x00000001 /* 0.000000 */
    *NOP t0
    +MUX.i32 r6:t1, t0, r7, t1
    *NOP t0
    +IADD.s32 r7:t1, r2, 0x00000080 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r7, t1, @r11
}

clause_62:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *FADD.f32 t0, r13, r11.neg
    +FADD.f32.clamp_0_1 r6:t1, r6, #0.x.neg
    *FMA.f32 r7:t0, t1, t0, r11
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r14, r12.neg
    *FMA.f32 r6:t0, r6, t1, r12
    +NOP t1
    *NOP t0
    +IADD.s32 r8:t1, r2, 0x00000098 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r8, t1, @r8
}

clause_68:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +WMASK.subgroup8 r9:t1, 0xffffffff /* -nan */, fill:0
    *NOP t0
    +ISUB.s32 t1, #0.x, t1
    *LSHIFT_AND.i32 t0, r9, t1, #0
    +NOP t1
    *CLZ.u32 t0, t0
    +ISUB.s32 t1, 0x0000001f /* 0.000000 */, t
    *NOP t0
    +SWZ.v4i8 t1, t1.b0000
    *NOP t0
    +CLPER.i32.subgroup8.zero r9:t1, r8, t1
    *NOP t0
    +ICMP.i32.m1.eq t1, t1, r8
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_78
}

clause_75:
ds(0) nbb r_uncond tex dwb(0) 
{
    *NOP t0
    +MOV.i32 r11:t1, r9
    *NOP t0
    +TEXC.skip t1, r7, r6, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r11
    *NOP t0
    +JUMP t1, clause_80
}

clause_78:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_68
}

clause_80:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +MOV.i32 r6:t1, r11
    *MOV.i32 r7:t0, r12
    +MOV.i32 r8:t1, r13
    *NOP t0
    +MOV.i32 r9:t1, r14
}

clause_83:
ds(0) nbb r_uncond ncph next_load dwb(0) 
{
    *NOP t0
    +FADD.f32.clamp_0_1 r11:t1, 0x3f000000 /* 0.500000 */, r5.neg
    *FMA.f32 r6:t0, r6, t1, #0.neg
    +NOP t1
    *FMA.f32 r7:t0, r7, r11, #0.neg
    +NOP t1
    *FMA.f32 r8:t0, r8, r11, #0.neg
    +NOP t1
    *FMA.f32 r9:t0, r9, r11, #0.neg
    +NOP t1
    *FCMP.f32.ge.m1 t0, #0, r10
    +BRANCHZ.i16.eq t1, t.h0, clause_91
}

clause_88:
ds(0) nbb r_uncond 
{
    *NOP t0
    +MOV.i32 r5:t1, r6
    *MOV.i32 r6:t0, r7
    +MOV.i32 r7:t1, r8
    *MOV.i32 r8:t0, r9
    +JUMP t1, clause_104
}

clause_91:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r11:t1, r2, 0x00000060 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r11, t1, @r11
}

clause_95:
ds(0) nbb ncph 
{
    *FMA.f32 t0, r10, 0x3f000000 /* 0.500000 */.neg, r5.abs
    +FADD.f32.clamp_0_1 r10:t1, 0x3f000000 /* 0.500000 */, t.neg
    *FMA.f32 r5:t0, r14, t1.neg, 0x3f800000 /* 1.000000 */
    +NOP t1
}

clause_98:
ds(0) nbb r_uncond ncph 
{
    *FMA.f32 r6:t0, r6, r5, #0.neg
    +NOP t1
    *FMA.f32 r7:t0, r7, r5, #0.neg
    +NOP t1
    *FMA.f32 r8:t0, r8, r5, #0.neg
    +NOP t1
    *FMA.f32 r9:t0, r9, r5, #0.neg
    +NOP t1
    *FMA.f32 r5:t0, r11, r10, r6
    +NOP t1
    *FMA.f32 r6:t0, r12, r10, r7
    +NOP t1
    *FMA.f32 r7:t0, r13, r10, r8
    +NOP t1
    *FMA.f32 r8:t0, r14, r10, r9
    +NOP t1
}

clause_104:
ds(0) nbb r_uncond 
{
    *NOP t0
    +JUMP t1, clause_109
}

clause_106:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r5:t1, #0.x
    *MOV.i32 r6:t0, #0
    +MOV.i32 r7:t1, #0.x
    *NOP t0
    +MOV.i32 r8:t1, #0.x
}

clause_109:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r4, 0x00000001 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_184
}

clause_112:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r5:t1, r2, 0x00000030 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r5, t1, @r5
}

clause_116:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r5:t1, r0, r5.neg
    *FADD.f32 r6:t0, r1, r6.neg
    +FADD.f32 r11:t1, t.abs, #0.x.neg
    *NOP t0
    +FCMP.f32.ge.m1 r12:t1, t0, #0.x
}

clause_119:
ds(0) nbb ncph 
{
    *NOP t0
    +MUX.i32 r13:t1, r5, r11, r12
    *CSEL.i32.eq r11:t0, r12, #0, r11, r5
    +FCMP.f32.ge.m1 t1, t.abs, 0x5d5e0b6b /* 999999984306749440.000000 */
    *NOP t0
    +MUX.i32 r14:t1, 0x3f800000 /* 1.000000 */, 0x3e800000 /* 0.250000 */, t1
    *FMA.f32 t0, r11, t1, #0.neg
    +NOP t1
    *FMA.f32 t0, r13, r14, #0.neg
    +FRCP.f32 r11:t1, t0
    *FMA.f32 r13:t0, t0.abs, t1.abs, #0.neg
    +NOP t1
    *NOP t0
    +FCMP.f32.eq.m1 t1, r6.abs, r5.abs
    *NOP t0
    +MUX.i32 r13:t1, r13, 0x3f800000 /* 1.000000 */, t1
}

clause_126:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FRCP.f32 t1, r13
    *FCMP.f32.ge.m1 r14:t0, 0x3f800000 /* 1.000000 */, r13
    +MUX.i32 r15:t1, t1, r13, t
    *FMA.f32 r48:t0, t1, t1, #0.neg
    +NOP t1
    *FMA.f32 t0, 0xbc46c6a5 /* -0.012132 */, t0, 0x3d5be101 /* 0.053681 */
    +NOP t1
    *FMA.f32 t0, t0, r48, 0xbdf0555d /* -0.117350 */
    +NOP t1
    *FMA.f32 t0, t0, r48, 0x3e468bc1 /* 0.193892 */
    +NOP t1
    *FMA.f32 t0, t0, r48, 0xbeaa5476 /* -0.332676 */
    +NOP t1
    *FMA.f32 r48:t0, t0, r48, 0x3f7ffea5 /* 0.999979 */
    +NOP t1
}

clause_134:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +MUX.i32 t1, 0xbfc90fdb /* -1.570796 */, 0x00000000 /* 0.000000 */, r14
    *FMA.f32 r14:t0, r15, r48, t1
    +NOP t1
    *LSHIFT_AND.i32 r13:t0, r13, 0x80000000 /* -0.000000 */, #0
    +NOP t1
    *LSHIFT_AND.i32 t0, r14, 0x7fffffff /* nan */, #0
    +NOP t1
    *LSHIFT_OR.i32 r13:t0, t0, r13, #0
    +IADD.s32 r9:t1, r2, 0x00000040 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *CSEL.i32.eq r12:t0, r12, #0, #0, 0x3f800000 /* 1.000000 */
    +LOAD.i64 t1, r9, t1, @r9
}

clause_141:
ds(0) nbb ncph 
{
    *FMA.f32 r12:t0, r12, 0x3fc90fdb /* 1.570796 */, r13
    +NOP t1
    *FADD.f32 t0, t0.neg, #0.neg
    +FMIN.f32 t1, r5, r11
    *FCMP.f32.lt.m1 t0, t1, #0
    +MUX.i32 t1, r12, t0, t
    *NOP t0
    +FADD.f32 r11:t1, t1, r9.neg
    *FMA.f32 t0, t1, 0x3e22f983 /* 0.159155 */, #0.neg
    +FROUND.f32.rtn t1, t
    *FMA.f32 r11:t0, 0xc0c90fdb /* -6.283185 */, t1, r11
    +NOP t1
    *FMA.f32 t0, r6, r6, #0.neg
    +NOP t1
    *FMA.f32 r12:t0, r5, r5, t0
    +NOP t1
}

clause_148:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r13:t1, r9, r10
    *FMA.f32 r14:t0, r9, 0x3f22f98c /* 0.636620 */, 0x49400000 /* 786432.000000 */
    +FADD.f32 t1, t, 0x49400000 /* 786432.000000 */.neg
    *FMA.f32 r9:t0, t1, 0xbfc90fd0 /* -1.570795 */, r9
    +NOP t1
    *FMA_RSCALE.f32 r48:t0, t0, t0, #0.neg, 0xffffffff /* -nan */
    +FSIN_TABLE.u6 r15:t1, r14
    *FMA.f32 t0, t0, t1.neg, #0.neg
    +FCOS_TABLE.u6 r14:t1, r14
    *FMA.f32.clamp_m1_1 t0, r9, t1, t0
    +NOP t1
    *NOP t0
    +FADD.f32 t1, t0, r15
    *FMA.f32 r49:t0, t1, r7.neg, r5
    +NOP t1
}

clause_155:
ds(0) nbb ncph 
{
    *FMA.f32 t0, r48, r14.neg, #0.neg
    +NOP t1
    *FMA.f32.clamp_m1_1 t0, r9, r15.neg, t0
    +NOP t1
    *NOP t0
    +FADD.f32 t1, t0, r14
    *FMA.f32 t0, t1, r7, r6
    +NOP t1
    *FMA.f32 t0, t0, t0, #0.neg
    +NOP t1
    *FMA.f32 r9:t0, r49, r49, t0
    +NOP t1
    *FMA.f32 r14:t0, r13, 0x3f22f98c /* 0.636620 */, 0x49400000 /* 786432.000000 */
    +NOP t1
    *NOP t0
    +FADD.f32 r15:t1, t0, 0x49400000 /* 786432.000000 */.neg
}

clause_161:
ds(0) nbb ncph 
{
    *FMA.f32 r13:t0, r15, 0xbfc90fd0 /* -1.570795 */, r13
    +NOP t1
    *FMA_RSCALE.f32 r48:t0, t0, t0, #0.neg, 0xffffffff /* -nan */
    +FSIN_TABLE.u6 r15:t1, r14
    *FMA.f32 t0, t0, t1.neg, #0.neg
    +FCOS_TABLE.u6 r14:t1, r14
    *FMA.f32.clamp_m1_1 t0, r13, t1, t0
    +NOP t1
    *NOP t0
    +FADD.f32 t1, t0, r15
    *FMA.f32 r5:t0, t1, r7.neg, r5
    +NOP t1
    *FMA.f32 t0, r48, r14.neg, #0.neg
    +NOP t1
    *FMA.f32.clamp_m1_1 r13:t0, r13, r15.neg, t0
    +NOP t1
}

clause_167:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FADD.f32 t1, r13, r14
    *FMA.f32 r6:t0, t1, r7, r6
    +NOP t1
    *NOP t0
    +FRSQ.f32 t1, r12
    *FMA.f32 t0, r6, r6, #0.neg
    +FRCP.f32 r12:t1, t1
    *FMA.f32 r5:t0, r5, r5, t0
    +FRSQ.f32 t1, r9
    *NOP t0
    +FRCP.f32 r6:t1, t1
    *NOP t0
    +FRSQ.f32 t1, r5
    *NOP t0
    +FRCP.f32 r5:t1, t1
}

clause_173:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +FMIN.f32 r5:t1, r6, r5
    *FADD.f32 t0, r12, r7.neg
    +FMIN.f32 t1, 0x40c90fdb /* 6.283185 */, r11
    *FADD.f32 t0, t0.abs, #0.neg
    +FCMP.f32.ge.m1 t1, r10, t1
    *NOP t0
    +MUX.i32 r5:t1, r5, t0, t1
    *NOP t0
    +IADD.s32 r6:t1, r2, 0x00000050 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r6, t1, @r9
}

clause_179:
ds(0) nbb r_uncond 
{
    *FADD.f32 t0, r5, r8.neg
    +FADD.f32.clamp_0_1 r5:t1, 0x3f000000 /* 0.500000 */, t.neg
    *FMA.f32 r9:t0, r9, t1, #0.neg
    +NOP t1
    *FMA.f32 r6:t0, r10, r5, #0.neg
    +NOP t1
    *FMA.f32 r7:t0, r11, r5, #0.neg
    +NOP t1
    *FMA.f32 r5:t0, r12, r5, #0.neg
    +JUMP t1, clause_186
}

clause_184:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r9:t1, r5
    *NOP t0
    +MOV.i32 r5:t1, r8
}

clause_186:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r8:t0, r9
    +ICMP.i32.m1.eq t1, r4, 0x00000002 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_354
}

clause_189:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r5:t1, r2, 0x00000030 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r5, t1, @r5
}

clause_193:
ds(0) nbb r_uncond load ncph 
{
    *NOP t0
    +IADD.s32 r9:t1, r2, 0x00000040 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 r10:t1, t1, r3
    *NOP t0
    +F32_TO_S32.rtz r7:t1, r7
    *NOP t0
    +IADD.s32 r11:t1, t1, 0xfffffffe /* -nan */
    *NOP t0
    +ICMP.s32.m1.gt r12:t1, #0.x, t1
    *NOP t0
    +LOAD.i64 t1, r9, r10, @r9
    *NOP t0
    +BRANCHZ.i16.eq t1, r12.h0, clause_203
}

clause_200:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +MOV.i32 r5:t1, #0.x
    *MOV.i32 r6:t0, #0
    +MOV.i32 r7:t1, #0.x
    *MOV.i32 r8:t0, #0
    +JUMP t1, clause_351
}

clause_203:
ds(0) nbb ncph next_load dwb(0) 
{
    *FADD.f32 t0, r0, r5.neg
    +FRCP.f32 t1, r6
    *FMA.f32 r14:t0, t0, t1, #0.neg
    +S32_TO_F32 t1, r11
    *NOP t0
    +FMIN.f32 r15:t1, t0, t1
}

clause_206:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +F32_TO_S32.rtz t1, r15
    *CSEL.s32.gt t0, r11, t1, t1, r11
    +FCMP.f32.lt.m1 t1, #0.x, r14
    *CSEL.i32.eq r14:t0, t1, #0, #0, t0
    +IADD.s32 t1, t, 0xffffffff /* -nan */
    *CSEL.s32.gt t0, t1, #0, t1, #0
    +NOP t1
    *CSEL.s32.gt r15:t0, r11, t0, t0, r11
    +IADD.s32 r12:t1, r2, 0x00000090 /* 0.000000 */
    *RSHIFT_OR.i32 r48:t0, t0, #0, 0x0000001c /* 0.000000 */
    +ICMP.u32.gt t1, r2, t1
    *ARSHIFT.i32 t0, r15, #0, 0x0000001f /* 0.000000 */
    +IADD.s32 t1, t1, r3
    *LSHIFT_OR.i32 r49:t0, t0, #0, 0x00000004 /* 0.000000 */
    +LOAD.i64 t1, r12, t1, @r12
}

clause_213:
ds(0) nbb load ncph next_load dwb(0) 
{
    *LSHIFT_OR.i32 r48:t0, r49, r48, #0
    +NOP t1
    *LSHIFT_OR.i32 r49:t0, r15, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r50:t1, r12, t
    *NOP t0
    +IADD.s32 r48:t1, r13, r48
    *NOP t0
    +ICMP.u32.gt t1, r12, r50
    *NOP t0
    +IADD.s32 r48:t1, t1, r48
    *NOP t0
    +IADD.s32 r15:t1, r15, 0x00000001 /* 0.000000 */
    *NOP t0
    +LOAD.i64 t1, r50, r48, @r50
    *RSHIFT_OR.i32 r48:t0, r15, #0, 0x0000001c /* 0.000000 */
    +NOP t1
}

clause_220:
ds(0) nbb load ncph dwb(0) 
{
    *ARSHIFT.i32 t0, r15, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, #0, 0x00000004 /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 r15:t0, t0, r48, #0
    +IADD.s32 t1, r49, 0x00000010 /* 0.000000 */
    *NOP t0
    +IADD.s32 r48:t1, r12, t1
    *NOP t0
    +IADD.s32 r15:t1, r13, r15
    *NOP t0
    +ICMP.u32.gt t1, r12, r48
    *NOP t0
    +IADD.s32 t1, t1, r15
    *NOP t0
    +LOAD.i64 t1, r48, t1, @r48
}

clause_227:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r15:t1, r48, r50.neg
    *NOP t0
    +FADD.f32 r48:t1, r49, r51.neg
    *NOP t0
    +FADD.f32 r49:t1, r0, r50.neg
}

clause_230:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r50:t1, r1, r51.neg
    *FMA.f32 t0, t1, r48, #0.neg
    +NOP t1
    *FMA.f32 r51:t0, r49, r15, t0
    +NOP t1
    *FMA.f32 t0, r48, r48, #0.neg
    +NOP t1
    *FMA.f32 t0, r15, r15, t0
    +FMAX.f32 t1, t, 0x358637bd /* 0.000001 */
    *NOP t0
    +FRCP.f32 t1, t1
    *FMA.f32.clamp_0_1 r51:t0, r51, t1, #0.neg
    +NOP t1
    *FMA.f32 r15:t0, r15, t0.neg, r49
    +NOP t1
}

clause_236:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 t0, r48, r51.neg, r50
    +NOP t1
    *FMA.f32 t0, t0, t0, #0.neg
    +NOP t1
    *FMA.f32 r15:t0, r15, r15, t0
    +NOP t1
    *CSEL.s32.gt t0, r14, #0, r14, #0
    +NOP t1
    *CSEL.s32.gt r48:t0, r11, t0, t0, r11
    +NOP t1
    *RSHIFT_OR.i32 r49:t0, t0, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r48, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 r50:t0, t0, #0, 0x00000004 /* 0.000000 */
    +NOP t1
}

clause_243:
ds(0) nbb load ncph next_load dwb(0) 
{
    *LSHIFT_OR.i32 r49:t0, r50, r49, #0
    +NOP t1
    *LSHIFT_OR.i32 r50:t0, r48, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r51:t1, r12, t
    *NOP t0
    +IADD.s32 r49:t1, r13, r49
    *NOP t0
    +ICMP.u32.gt t1, r12, r51
    *NOP t0
    +IADD.s32 r49:t1, t1, r49
    *NOP t0
    +IADD.s32 r48:t1, r48, 0x00000001 /* 0.000000 */
    *NOP t0
    +LOAD.i64 t1, r51, r49, @r51
    *RSHIFT_OR.i32 r49:t0, r48, #0, 0x0000001c /* 0.000000 */
    +NOP t1
}

clause_250:
ds(0) nbb load ncph dwb(0) 
{
    *ARSHIFT.i32 t0, r48, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, #0, 0x00000004 /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 r48:t0, t0, r49, #0
    +IADD.s32 t1, r50, 0x00000010 /* 0.000000 */
    *NOP t0
    +IADD.s32 r49:t1, r12, t1
    *NOP t0
    +IADD.s32 r48:t1, r13, r48
    *NOP t0
    +ICMP.u32.gt t1, r12, r49
    *NOP t0
    +IADD.s32 t1, t1, r48
    *NOP t0
    +LOAD.i64 t1, r49, t1, @r48
}

clause_257:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r48:t1, r48, r51.neg
    *NOP t0
    +FADD.f32 r50:t1, r0, r51.neg
    *FADD.f32 r49:t0, r49, r52.neg
    +FADD.f32 r51:t1, r1, r52.neg
    *FMA.f32 t0, t1, t0, #0.neg
    +NOP t1
    *FMA.f32 r52:t0, r50, r48, t0
    +NOP t1
    *FMA.f32 t0, r49, r49, #0.neg
    +NOP t1
    *FMA.f32 t0, r48, r48, t0
    +NOP t1
    *NOP t0
    +FMAX.f32 r53:t1, t0, 0x358637bd /* 0.000001 */
}

clause_263:
ds(0) nbb ncph 
{
    *NOP t0
    +FRCP.f32 t1, r53
    *FMA.f32.clamp_0_1 r52:t0, r52, t1, #0.neg
    +NOP t1
    *FMA.f32 r48:t0, r48, t0.neg, r50
    +NOP t1
    *FMA.f32 r49:t0, r49, r52.neg, r51
    +NOP t1
    *NOP t0
    +FRSQ.f32 t1, r15
    *FMA.f32 t0, r49, r49, #0.neg
    +FRCP.f32 t1, t1
    *FMA.f32 t0, r48, r48, t0
    +FMIN.f32 r15:t1, 0x4e6e6b28 /* 1000000000.000000 */, t1
    *NOP t0
    +FRSQ.f32 r48:t1, t0
}

clause_269:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FRCP.f32 t1, r48
    *NOP t0
    +FMIN.f32 r15:t1, r15, t1
    *NOP t0
    +IADD.s32 r48:t1, r14, 0x00000001 /* 0.000000 */
    *CSEL.s32.gt t0, t1, #0, t1, #0
    +NOP t1
    *CSEL.s32.gt r11:t0, r11, t0, t0, r11
    +NOP t1
    *RSHIFT_OR.i32 r49:t0, t0, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r11, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 r50:t0, t0, #0, 0x00000004 /* 0.000000 */
    +NOP t1
}

clause_276:
ds(0) nbb load ncph next_load dwb(0) 
{
    *LSHIFT_OR.i32 r49:t0, r50, r49, #0
    +NOP t1
    *LSHIFT_OR.i32 r50:t0, r11, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r51:t1, r12, t
    *NOP t0
    +IADD.s32 r49:t1, r13, r49
    *NOP t0
    +ICMP.u32.gt t1, r12, r51
    *NOP t0
    +IADD.s32 r49:t1, t1, r49
    *NOP t0
    +IADD.s32 r11:t1, r11, 0x00000001 /* 0.000000 */
    *NOP t0
    +LOAD.i64 t1, r51, r49, @r51
    *RSHIFT_OR.i32 r49:t0, r11, #0, 0x0000001c /* 0.000000 */
    +NOP t1
}

clause_283:
ds(0) nbb load ncph dwb(0) 
{
    *ARSHIFT.i32 t0, r11, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, #0, 0x00000004 /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 r11:t0, t0, r49, #0
    +IADD.s32 t1, r50, 0x00000010 /* 0.000000 */
    *NOP t0
    +IADD.s32 r49:t1, r12, t1
    *NOP t0
    +IADD.s32 r11:t1, r13, r11
    *NOP t0
    +ICMP.u32.gt t1, r12, r49
    *NOP t0
    +IADD.s32 t1, t1, r11
    *NOP t0
    +LOAD.i64 t1, r49, t1, @r49
}

clause_290:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r11:t1, r49, r51.neg
    *NOP t0
    +FADD.f32 r49:t1, r50, r52.neg
    *NOP t0
    +FADD.f32 r50:t1, r0, r51.neg
    *NOP t0
    +FADD.f32 r51:t1, r1, r52.neg
    *FMA.f32 r52:t0, t1, r49, #0.neg
    +NOP t1
}

clause_294:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 r52:t0, r50, r11, r52
    +NOP t1
    *FMA.f32 t0, r49, r49, #0.neg
    +NOP t1
    *FMA.f32 t0, r11, r11, t0
    +FMAX.f32 t1, t, 0x358637bd /* 0.000001 */
    *NOP t0
    +FRCP.f32 t1, t1
    *FMA.f32.clamp_0_1 r52:t0, r52, t1, #0.neg
    +NOP t1
    *FMA.f32 r11:t0, r11, t0.neg, r50
    +NOP t1
    *FMA.f32 t0, r49, r52.neg, r51
    +NOP t1
    *FMA.f32 r49:t0, t0, t0, #0.neg
    +NOP t1
}

clause_300:
ds(0) nbb load ncph dwb(0) 
{
    *FMA.f32 t0, r11, r11, r49
    +NOP t1
    *NOP t0
    +FRSQ.f32 t1, t0
    *NOP t0
    +FRCP.f32 t1, t1
    *NOP t0
    +FMIN.f32 r11:t1, r15, t1
    *NOP t0
    +IADD.s32 r15:t1, r2, 0x00000050 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r15, t1, @r49
}

clause_306:
ds(0) nbb r_uncond ncph 
{
    *FADD.f32 t0, r11, r8.neg
    +FADD.f32.clamp_0_1 r8:t1, 0x3f000000 /* 0.500000 */, t.neg
    *FMA.f32 r11:t0, r49, t1, #0.neg
    +NOP t1
    *FMA.f32 r15:t0, r50, r8, #0.neg
    +NOP t1
    *FMA.f32 r49:t0, r51, r8, #0.neg
    +FCMP.f32.ge.m1 t1, 0x3f000000 /* 0.500000 */, r10
    *FMA.f32 r8:t0, r52, r8, #0.neg
    +BRANCHZ.i16.eq t1, t1.h0, clause_314
}

clause_311:
ds(0) nbb r_uncond dwb(0) 
{
    *MOV.i32 r5:t0, r11
    +MOV.i32 r6:t1, r15
    *MOV.i32 r7:t0, r49
    +JUMP t1, clause_351
}

clause_314:
ds(0) nbb ncph next_load dwb(0) 
{
    *ARSHIFT.i32 t0, r14, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 r10:t0, t0, #0, 0x00000004 /* 0.000000 */
    +NOP t1
    *RSHIFT_OR.i32 t0, r14, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 r10:t0, r10, t0, #0
    +NOP t1
}

clause_318:
ds(0) nbb load ncph next_load dwb(0) 
{
    *ARSHIFT.i32 r50:t0, r48, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *RSHIFT_OR.i32 r48:t0, r48, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, r50, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r10:t1, r13, r10
    *LSHIFT_OR.i32 t0, t0, r48, #0
    +IADD.s32 r13:t1, r13, t
    *LSHIFT_OR.i32 r14:t0, r14, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r48:t1, r12, t
    *NOP t0
    +ICMP.u32.gt t1, r12, t1
    *NOP t0
    +IADD.s32 t1, t1, r10
    *NOP t0
    +LOAD.i64 t1, r48, t1, @r50
}

clause_325:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 t1, r14, 0x00000010 /* 0.000000 */
    *NOP t0
    +IADD.s32 r14:t1, r12, t1
    *NOP t0
    +ICMP.u32.gt t1, r12, t1
    *NOP t0
    +IADD.s32 t1, t1, r13
    *NOP t0
    +LOAD.i64 t1, r14, t1, @r12
}

clause_329:
ds(0) nbb ncph 
{
    *NOP t0
    +FMAX.f32 t1, r0, r50
    *NOP t0
    +FMIN.f32 r10:t1, t1, r12
    *NOP t0
    +FADD.f32 t1, r12, r50.neg
    *NOP t0
    +FMAX.f32 r12:t1, t1, 0x358637bd /* 0.000001 */
}

clause_333:
ds(0) nbb ncph next_load dwb(0) 
{
    *FADD.f32 t0, r10, r50.neg
    +FRCP.f32 t1, r12
    *FMA.f32 r10:t0, t0, t1, #0.neg
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r13, r51.neg
    *FMA.f32 t0, r10, t1, r51
    +NOP t1
    *FADD.f32 t0, r1, r9.neg
    +FADD.f32 t1, t0, r1.neg
    *FADD.f32.clamp_0_1 t0, 0x3f000000 /* 0.500000 */, t0.neg
    +FADD.f32.clamp_0_1 t1, 0x3f000000 /* 0.500000 */, t1.neg
    *FMA.f32 r9:t0, t1, t0, #0.neg
    +IADD.s32 t1, r7, 0xffffffff /* -nan */
    *NOP t0
    +S32_TO_F32 r7:t1, t1
}

clause_339:
ds(0) nbb load ncph dwb(0) 
{
    *FMA.f32 r6:t0, r6, r7, r5
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r5, r0.neg
    *FADD.f32.clamp_0_1 t0, 0x3f000000 /* 0.500000 */, t1.neg
    +FADD.f32 t1, r0, r6.neg
    *FMA.f32 t0, r9, t0, #0.neg
    +FADD.f32.clamp_0_1 t1, 0x3f000000 /* 0.500000 */, t1.neg
    *FMA.f32 r5:t0, t0, t1, #0.neg
    +IADD.s32 r6:t1, r2, 0x00000060 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r6, t1, @r50
}

clause_345:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *FMA.f32 r6:t0, r53, r5, #0.neg
    +NOP t1
    *FMA.f32 r7:t0, r52, r5, #0.neg
    +NOP t1
    *FMA.f32 r9:t0, r51, r5, #0.neg
    +NOP t1
    *FMA.f32 r5:t0, r50, r5, #0.neg
    +FADD.f32 r10:t1, 0x3f800000 /* 1.000000 */, r8.neg
    *FMA.f32 r8:t0, r6, t1, r8
    +NOP t1
    *FMA.f32 r7:t0, r7, r10, r49
    +NOP t1
    *FMA.f32 r6:t0, r9, r10, r15
    +NOP t1
    *FMA.f32 r5:t0, r5, r10, r11
    +NOP t1
}

clause_351:
ds(0) nbb r_uncond 
{
    *NOP t0
    +MOV.i32 r9:t1, r5
    *MOV.i32 r5:t0, r8
    +JUMP t1, clause_355
}

clause_354:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r9:t1, r8
}

clause_355:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r8:t0, r9
    +ICMP.i32.m1.eq t1, r4, 0x00000003 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_406
}

clause_358:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r5:t1, r2, 0x00000030 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r5, t1, @r9
}

clause_362:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r7:t1, r2, 0x00000040 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r7, t1, @r5
}

clause_366:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r6:t1, r2, 0x00000080 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r6, t1, @r48
    *NOP t0
    +FADD.f32 r6:t1, r1, r10.neg
    *NOP t0
    +FRCP.f32 r8:t1, r12
}

clause_371:
ds(0) nbb ncph 
{
    *FMA.f32 r8:t0, r6, r8, #0.neg
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r51, r49.neg
    *FMA.f32 r7:t0, r8, t1, r49
    +NOP t1
    *FADD.f32 r8:t0, r0, r9.neg
    +FRCP.f32 t1, r11
    *FMA.f32 r10:t0, t0, t1, #0.neg
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r50, r48.neg
    *FMA.f32 r9:t0, r10, t1, r48
    +NOP t1
    *FMA.f32 r6:t0, r12, 0x3f000000 /* 0.500000 */.neg, r6
    +NOP t1
}

clause_377:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 t0, r11, 0x3f000000 /* 0.500000 */.neg, r8
    +NOP t1
    *FMA.f32 r8:t0, r11, 0x3f000000 /* 0.500000 */.neg, t0.abs
    +NOP t1
    *FMA.f32 t0, r12, 0x3f000000 /* 0.500000 */.neg, r6.abs
    +FADD.f32 r6:t1, t, r5
    *FADD.f32 r8:t0, r8, r5
    +FADD.f32.clamp_0_inf t1, t1, #0.x.neg
    *FMA.f32 t0, t1, t1, #0.neg
    +FADD.f32.clamp_0_inf t1, t0, #0.x.neg
    *FMA.f32 r10:t0, t1, t1, t0
    +NOP t1
    *NOP t0
    +FMAX.f32 r6:t1, r8, r6
    *NOP t0
    +FRSQ.f32 r8:t1, r10
}

clause_383:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *NOP t0
    +FMIN.f32 r6:t1, r6, #0.x
    *NOP t0
    +FRCP.f32 t1, r8
    *FADD.f32 t0, t1, r6
    +FADD.f32 t1, t, r5.neg
    *FCMP.f32.lt.m1 t0, #0, r5
    +FADD.f32.clamp_0_1 t1, 0x3f000000 /* 0.500000 */, t1.neg
    *CSEL.i32.eq r5:t0, t0, #0, 0x3f800000 /* 1.000000 */, t1
    +IADD.s32 r8:t1, r2, 0x00000098 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r8, t1, @r8
}

clause_390:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +WMASK.subgroup8 r6:t1, 0xffffffff /* -nan */, fill:0
    *NOP t0
    +ISUB.s32 t1, #0.x, t1
    *LSHIFT_AND.i32 t0, r6, t1, #0
    +NOP t1
    *CLZ.u32 t0, t0
    +ISUB.s32 t1, 0x0000001f /* 0.000000 */, t
    *NOP t0
    +SWZ.v4i8 t1, t1.b0000
    *NOP t0
    +CLPER.i32.subgroup8.zero r6:t1, r8, t1
    *NOP t0
    +ICMP.i32.m1.eq t1, t1, r8
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_400
}

clause_397:
ds(0) nbb r_uncond tex dwb(0) 
{
    *NOP t0
    +TEXC.skip t1, r9, r7, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r6
    *NOP t0
    +JUMP t1, clause_402
}

clause_400:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_390
}

clause_402:
ds(0) nbb r_uncond 
{
    *FMA.f32 r10:t0, r6, r5, #0.neg
    +NOP t1
    *FMA.f32 r6:t0, r7, r5, #0.neg
    +NOP t1
    *FMA.f32 r7:t0, r8, r5, #0.neg
    +NOP t1
    *FMA.f32 r5:t0, r9, r5, #0.neg
    +JUMP t1, clause_407
}

clause_406:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r10:t1, r8
}

clause_407:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r4, 0x00000004 /* 0.000000 */
    *MOV.i32 r8:t0, r10
    +BRANCHZ.i16.eq t1, t1.h0, clause_576
}

clause_410:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r5:t1, r2, 0x00000030 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i64 t1, r5, t1, @r5
}

clause_414:
ds(0) nbb r_uncond load ncph 
{
    *NOP t0
    +IADD.s32 r5:t1, r2, 0x00000090 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i64 t1, r5, t1, @r7
    *NOP t0
    +F32_TO_S32.rtz r5:t1, r6
    *MOV.i32 r6:t0, #0
    +MOV.i32 r9:t1, #0.x
    *MOV.i32 r10:t0, #0
    +MOV.i32 r11:t1, #0.x
    *NOP t0
    +MOV.i32 r12:t1, #0.x
}

clause_420:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +ICMP.s32.m1.gt t1, r5, r6
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_425
}

clause_423:
ds(0) nbb 
{
    *NOP t0
    +JUMP t1, clause_427
}

clause_425:
ds(0) nbb r_uncond next_load dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_514
}

clause_427:
ds(0) nbb ncph next_load dwb(0) 
{
    *LSHIFT_OR.i32 r13:t0, r6, #0, 0x00000001 /* 0.000000 */
    +NOP t1
    *RSHIFT_OR.i32 r14:t0, t0, #0, 0x0000001c /* 0.000000 */
    +NOP t1
}

clause_430:
ds(0) nbb load ncph dwb(0) 
{
    *ARSHIFT.i32 t0, r13, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, #0, 0x00000004 /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 r14:t0, t0, r14, #0
    +NOP t1
    *LSHIFT_OR.i32 r15:t0, r6, #0, 0x00000005 /* 0.000000 */
    +IADD.s32 r48:t1, r7, t
    *NOP t0
    +IADD.s32 r14:t1, r8, r14
    *NOP t0
    +ICMP.u32.gt t1, r7, r48
    *NOP t0
    +IADD.s32 t1, t1, r14
    *NOP t0
    +LOAD.i128 t1, r48, t1, @r48
}

clause_437:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FADD.f32 r14:t1, r48, r0.neg
    *NOP t0
    +FADD.f32 r48:t1, r49, r1.neg
    *NOP t0
    +FADD.f32 r49:t1, r50, r0.neg
}

clause_440:
ds(0) nbb load ncph dwb(0) 
{
    *FADD.f32 r50:t0, r51, r1.neg
    +IADD.s32 r13:t1, r13, 0x00000001 /* 0.000000 */
    *RSHIFT_OR.i32 r51:t0, t1, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r13, #0, 0x0000001f /* 0.000000 */
    +IADD.s32 t1, r15, 0x00000010 /* 0.000000 */
    *LSHIFT_OR.i32 t0, t0, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r15:t1, r7, t1
    *LSHIFT_OR.i32 t0, t0, r51, #0
    +IADD.s32 r13:t1, r8, t
    *NOP t0
    +ICMP.u32.gt t1, r7, r15
    *NOP t0
    +IADD.s32 t1, t1, r13
    *NOP t0
    +LOAD.i64 t1, r15, t1, @r51
}

clause_447:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r13:t1, r51, r0.neg
    *FADD.f32 r15:t0, r52, r1.neg
    +FCMP.f32.lt.m1 t1, #0.x, r48
    *CSEL.i32.eq t0, t1, #0, #0, 0x00000002 /* 0.000000 */
    +FCMP.f32.lt.m1 t1, 0x00000000 /* 0.000000 */, r50
    *CSEL.i32.eq t0, t1, #0, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r51:t1, t0, t
    *NOP t0
    +FCMP.f32.lt.m1 r52:t1, #0.x, r15
}

clause_452:
ds(0) nbb ncph 
{
    *CSEL.i32.eq t0, r52, #0, #0, 0x00000008 /* 0.000000 */
    +IADD.s32 r51:t1, r51, t
    *FMA.f32 t0, 0xc0000000 /* -2.000000 */, r50, r48
    +NOP t1
    *NOP t0
    +FADD.f32 r15:t1, t0, r15
    *NOP t0
    +FADD.f32 r50:t1, r48, r50.neg
    *FMA.f32 t0, r48, 0x3f000000 /* 0.500000 */, #0.neg
    +FRCP.f32 t1, t1
    *FMA.f32 t0, t0, t1, #0.neg
    +NOP t1
    *FCMP.f32.eq.m1 t0, r50, #0
    +MUX.i32 r52:t1, t0, #0.x, t
    *FMA.f32 r53:t0, r15, r48, #0.neg
    +NOP t1
}

clause_459:
ds(0) nbb ncph 
{
    *FMA.f32.clamp_0_inf t0, r50, r50, r53.neg
    +NOP t1
    *NOP t0
    +FRSQ.f32 t1, t0
    *NOP t0
    +FRCP.f32 r53:t1, t1
    *FADD.f32 t0, r50, t1.neg
    +FRCP.f32 r55:t1, r15
    *FMA.f32 r54:t0, t0, t1, #0.neg
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r50, r53
    *FMA.f32 r53:t0, t1, r55, #0.neg
    +FCMP.f32.lt.m1 r55:t1, r15.abs, 0x37800000 /* 0.000015 */
    *NOP t0
    +MUX.i32 r54:t1, r54, r52, t1
}

clause_465:
ds(0) nbb ncph 
{
    *NOP t0
    +MUX.i32 r52:t1, r53, r52, r55
    *FMA.f32 t0, 0xc0000000 /* -2.000000 */, r49, r14
    +NOP t1
    *NOP t0
    +FADD.f32 r53:t1, t0, r13
    *FADD.f32 r55:t0, r14, r49.neg
    +FADD.f32 r56:t1, t, t
    *FMA.f32 t0, r53, r54, t1.neg
    +NOP t1
    *FMA.f32 r54:t0, t0, r54, r14
    +NOP t1
    *FMA.f32.clamp_0_1 r57:t0, t0.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +NOP t1
    *RSHIFT_OR.i32 r51:t0, 0x00002e74 /* 0.000000 */, #0, r51
    +NOP t1
}

clause_472:
ds(0) nbb ncph 
{
    *FMA.f32 r56:t0, r53, r52, r56.neg
    +NOP t1
    *LSHIFT_AND.i32 t0, 0x00000001 /* 0.000000 */, r51, #0
    +ICMP.i32.m1.ne r58:t1, t, 0x00000000 /* 0.000000 */
    *FADD.f32.clamp_0_1 t0, r54, 0x3f000000 /* 0.500000 */
    +MUX.i32 r54:t1, 0x00000000 /* 0.000000 */, t, t1
    *NOP t0
    +FMAX.f32 t1, r12, r57
    *NOP t0
    +MUX.i32 r57:t1, r12, t1, r58
    *FMA.f32 r52:t0, r56, r52, r14
    +FADD.f32.clamp_0_1 r56:t1, t, 0x3f000000 /* 0.500000 */
    *LSHIFT_AND.i32 r51:t0, r51, 0x00000003 /* 0.000000 */, #0
    +ICMP.u32.m1.gt r58:t1, t, 0x00000001 /* 0.000000 */
    *FADD.f32 t0, r54, r56.neg
    +MUX.i32 r54:t1, r54, t, t1
}

clause_479:
ds(0) nbb ncph 
{
    *FCMP.f32.lt.m1 t0, #0, r14
    +MUX.i32 r56:t1, 0x00000000 /* 0.000000 */, 0x00000002 /* 0.000000 */, t
    *FCMP.f32.lt.m1 t0, #0, r49
    +MUX.i32 t1, 0x00000000 /* 0.000000 */, 0x00000004 /* 0.000000 */, t
    *FCMP.f32.lt.m1 t0, #0, r13
    +IADD.s32 t1, r56, t1
    *CSEL.i32.eq t0, t0, #0, #0, 0x00000008 /* 0.000000 */
    +IADD.s32 r13:t1, t1, t
    *FMA.f32 t0, r14, 0x3f000000 /* 0.500000 */, #0.neg
    +FRCP.f32 t1, r55
    *FMA.f32 r49:t0, t0, t1, #0.neg
    +NOP t1
    *FMA.f32 t0, r53, r14, #0.neg
    +NOP t1
    *FMA.f32.clamp_0_inf r14:t0, r55, r55, t0.neg
    +NOP t1
}

clause_486:
ds(0) nbb ncph 
{
    *FCMP.f32.eq.m1 t0, r55, #0
    +FRSQ.f32 t1, r14
    *CSEL.i32.eq r49:t0, t0, #0, r49, #0
    +FRCP.f32 r14:t1, t1
    *NOP t0
    +FADD.f32 r56:t1, r55, t1.neg
    *FADD.f32 r14:t0, r55, r14
    +FRCP.f32 r55:t1, r53
    *FMA.f32 r56:t0, r56, t1, #0.neg
    +NOP t1
    *FMA.f32 r14:t0, r14, r55, #0.neg
    +NOP t1
    *FCMP.f32.lt.m1 t0, r53.abs, 0x37800000 /* 0.000015 */
    +MUX.i32 r55:t1, r56, r49, t
    *NOP t0
    +MUX.i32 r14:t1, r14, r49, t0
}

clause_492:
ds(0) nbb ncph 
{
    *FMA.f32.clamp_0_1 r52:t0, r52.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +FADD.f32 r49:t1, r50, r50
    *FMA.f32 t0, r15, r55, t1.neg
    +NOP t1
    *FMA.f32 r50:t0, t0, r55, r48
    +NOP t1
    *FMA.f32.clamp_0_1 r53:t0, t0.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +NOP t1
    *FMA.f32 r15:t0, r15, r14, r49.neg
    +NOP t1
    *RSHIFT_OR.i32 r13:t0, 0x00002e74 /* 0.000000 */, #0, r13
    +FMAX.f32 t1, r57, r52
    *NOP t0
    +MUX.i32 r52:t1, r57, t1, r58
    *NOP t0
    +FADD.f32.clamp_0_1 r50:t1, r50, 0x3f000000 /* 0.500000 */
}

clause_499:
ds(0) nbb ncph 
{
    *LSHIFT_AND.i32 t0, 0x00000001 /* 0.000000 */, r13, #0
    +ICMP.i32.m1.ne r55:t1, t, 0x00000000 /* 0.000000 */
    *NOP t0
    +MUX.i32 r50:t1, #0.x, r50, t1
    *FMA.f32 t0, r15, r14, r48
    +FADD.f32.clamp_0_1 r15:t1, t, 0x3f000000 /* 0.500000 */
    *FMA.f32.clamp_0_1 r14:t0, t0.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +FMAX.f32 t1, r10, r53
    *NOP t0
    +MUX.i32 r53:t1, r10, t1, r55
    *LSHIFT_AND.i32 r13:t0, r13, 0x00000003 /* 0.000000 */, #0
    +ICMP.u32.m1.gt r48:t1, t, 0x00000001 /* 0.000000 */
    *FADD.f32 t0, r50, r15.neg
    +MUX.i32 r15:t1, r50, t, t1
    *NOP t0
    +FMAX.f32 r14:t1, r53, r14
}

clause_507:
ds(0) nbb r_uncond 
{
    *NOP t0
    +MUX.i32 r14:t1, r53, r14, r48
    *NOP t0
    +ICMP.i32.m1.eq r13:t1, r13, #0.x
    *NOP t0
    +MUX.i32 r15:t1, r15, #0.x, t1
    *NOP t0
    +MUX.i32 r10:t1, r14, r10, r13
    *FADD.f32 r9:t0, r9, r15.neg
    +ICMP.i32.m1.eq r51:t1, r51, #0.x
    *CSEL.i32.eq t0, t1, #0, r54, #0
    +FADD.f32 r11:t1, r11, t
    *NOP t0
    +IADD.s32 r6:t1, r6, 0x00000001 /* 0.000000 */
    *CSEL.i32.eq r12:t0, r51, #0, r52, r12
    +JUMP t1, clause_420
}

clause_514:
ds(0) nbb load ncph dwb(0) 
{
    *FMA.f32 t0, r9, r10, #0.neg
    +NOP t1
    *FMA.f32 r5:t0, r11, r12, t0
    +NOP t1
    *FADD.f32 t0, r12, r10
    +FMAX.f32 t1, t, 0x37800000 /* 0.000015 */
    *NOP t0
    +FRCP.f32 t1, t1
    *FMA.f32 r5:t0, r5.abs, t1, #0.neg
    +IADD.s32 r6:t1, r2, 0x0000002c /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r6, t1, @r6
}

clause_520:
ds(0) nbb r_uncond ncph next_load dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r6, #0.x
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_530
}

clause_523:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r6:t1, r2, 0x00000050 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r6, t1, @r12
}

clause_527:
ds(0) nbb r_uncond 
{
    *NOP t0
    +MOV.i32 r6:t1, r12
    *MOV.i32 r7:t0, r13
    +MOV.i32 r8:t1, r14
    *MOV.i32 r10:t0, r15
    +JUMP t1, clause_571
}

clause_530:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r7:t1, r2, 0x00000070 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r7, t1, @r12
}

clause_534:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r8:t1, r15, r13.neg
    *FADD.f32 r7:t0, r14, r12.neg
    +FADD.f32 r10:t1, r0, r12.neg
    *NOP t0
    +FADD.f32 r12:t1, r1, r13.neg
}

clause_537:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 t0, r12, r8, #0.neg
    +NOP t1
    *FMA.f32 r13:t0, r10, r7, t0
    +NOP t1
    *FMA.f32 t0, r8, r8, #0.neg
    +NOP t1
    *FMA.f32 t0, r7, r7, t0
    +NOP t1
    *FMA.f32 t0, r12, r12, #0.neg
    +FMAX.f32 t1, t0, 0x358637bd /* 0.000001 */
    *FMA.f32 t0, r10, r10, t0
    +FRCP.f32 r7:t1, t1
    *NOP t0
    +FRSQ.f32 t1, t0
    *NOP t0
    +FRCP.f32 r8:t1, t1
}

clause_543:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +FMAX.f32 t1, r14, 0x358637bd /* 0.000001 */
    *FMA.f32 r7:t0, r13, r7, #0.neg
    +FRCP.f32 t1, t1
    *FMA.f32 t0, r8, t1, #0.neg
    +ICMP.i32.m1.eq t1, r6, 0x00000001 /* 0.000000 */
    *NOP t0
    +MUX.i32 r6:t1, t0, r7, t1
    *NOP t0
    +IADD.s32 r7:t1, r2, 0x00000080 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r7, t1, @r12
}

clause_550:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *FADD.f32 t0, r14, r12.neg
    +FADD.f32.clamp_0_1 r6:t1, r6, #0.x.neg
    *FMA.f32 r7:t0, t1, t0, r12
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r15, r13.neg
    *FMA.f32 r6:t0, r6, t1, r13
    +NOP t1
    *NOP t0
    +IADD.s32 r8:t1, r2, 0x00000098 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r8, t1, @r8
}

clause_556:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +WMASK.subgroup8 r10:t1, 0xffffffff /* -nan */, fill:0
    *NOP t0
    +ISUB.s32 t1, #0.x, t1
    *LSHIFT_AND.i32 t0, r10, t1, #0
    +NOP t1
    *CLZ.u32 t0, t0
    +ISUB.s32 t1, 0x0000001f /* 0.000000 */, t
    *NOP t0
    +SWZ.v4i8 t1, t1.b0000
    *NOP t0
    +CLPER.i32.subgroup8.zero r10:t1, r8, t1
    *NOP t0
    +ICMP.i32.m1.eq t1, t1, r8
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_566
}

clause_563:
ds(0) nbb r_uncond tex dwb(0) 
{
    *NOP t0
    +MOV.i32 r12:t1, r10
    *NOP t0
    +TEXC.skip t1, r7, r6, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r12
    *NOP t0
    +JUMP t1, clause_568
}

clause_566:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_556
}

clause_568:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r6:t1, r12
    *MOV.i32 r7:t0, r13
    +MOV.i32 r8:t1, r14
    *NOP t0
    +MOV.i32 r10:t1, r15
}

clause_571:
ds(0) nbb r_uncond 
{
    *NOP t0
    +FMIN.f32 t1, r11.abs, r9.abs
    *NOP t0
    +FMAX.f32.clamp_0_1 r5:t1, r5, t1
    *FMA.f32 r9:t0, r6, t1, #0.neg
    +NOP t1
    *FMA.f32 r6:t0, r7, r5, #0.neg
    +NOP t1
    *FMA.f32 r7:t0, r8, r5, #0.neg
    +NOP t1
    *FMA.f32 r5:t0, r10, r5, #0.neg
    +JUMP t1, clause_577
}

clause_576:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r9:t1, r8
}

clause_577:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r8:t0, r9
    +ICMP.i32.m1.eq t1, r4, 0x00000005 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_609
}

clause_580:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r5:t1, r2, 0x00000030 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r5, t1, @r5
}

clause_584:
ds(0) nbb load ncph dwb(0) 
{
    *FADD.f32 t0, r1, r6.neg
    +FADD.f32 r6:t1, t.abs, r8.neg
    *NOP t0
    +FADD.f32 t1, r0, r5.neg
    *FADD.f32 r5:t0, t1.abs, r7.neg
    +IADD.s32 r7:t1, r2, 0x00000040 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i64 t1, r7, t1, @r7
}

clause_589:
ds(0) nbb ncph 
{
    *FADD.f32 r6:t0, r6, r7
    +FADD.f32.clamp_0_inf t1, t, #0.x.neg
    *FMA.f32 r9:t0, t1, t1, #0.neg
    +FADD.f32 r5:t1, r5, r7
    *NOP t0
    +FADD.f32.clamp_0_inf r10:t1, t1, #0.x.neg
}

clause_592:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 r9:t0, r10, r10, r9
    +NOP t1
    *NOP t0
    +FMAX.f32 r5:t1, r5, r6
    *NOP t0
    +FRSQ.f32 r6:t1, r9
    *NOP t0
    +FMIN.f32 r5:t1, r5, #0.x
    *NOP t0
    +FRCP.f32 t1, r6
    *FADD.f32 t0, t1, r5
    +FMAX.f32 t1, r8, 0x358637bd /* 0.000001 */
    *FADD.f32 r5:t0, t0, r7.neg
    +FRCP.f32 t1, t1
    *FMA.f32.clamp_0_1 r6:t0, t0, t1.neg, 0x3f000000 /* 0.500000 */
    +NOP t1
}

clause_598:
ds(0) nbb load ncph dwb(0) 
{
    *FMA.f32 r7:t0, 0xc0000000 /* -2.000000 */, r6, 0x40400000 /* 3.000000 */
    +NOP t1
    *FMA.f32 t0, r6, r6, #0.neg
    +NOP t1
    *FMA.f32 t0, t0, r7, #0.neg
    +FCMP.f32.lt.m1 t1, #0.x, r8
    *FADD.f32.clamp_0_1 t0, 0x3f000000 /* 0.500000 */, r5.neg
    +MUX.i32 r5:t1, t, t0, t1
    *NOP t0
    +IADD.s32 r6:t1, r2, 0x00000050 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r6, t1, @r6
}

clause_605:
ds(0) nbb r_uncond 
{
    *FMA.f32 r9:t0, r9, r5, #0.neg
    +NOP t1
    *FMA.f32 r8:t0, r8, r5, #0.neg
    +NOP t1
    *FMA.f32 r10:t0, r7, r5, #0.neg
    +NOP t1
    *FMA.f32 r11:t0, r6, r5, #0.neg
    +JUMP t1, clause_612
}

clause_609:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r11:t1, r8
    *MOV.i32 r10:t0, r6
    +MOV.i32 r8:t1, r7
    *NOP t0
    +MOV.i32 r9:t1, r5
}

clause_612:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r5:t0, r11
    +MOV.i32 r6:t1, r10
    *MOV.i32 r7:t0, r8
    +ICMP.i32.m1.eq t1, r4, 0x00000006 /* 0.000000 */
    *MOV.i32 r8:t0, r9
    +BRANCHZ.i16.eq t1, t1.h0, clause_651
}

clause_615:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r4:t1, r2, 0x00000030 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r4, t1, @r4
}

clause_619:
ds(0) nbb load ncph dwb(0) 
{
    *FADD.f32 t0, r1, r5.neg
    +FRCP.f32 t1, r7
    *FMA.f32 r1:t0, t0, t1, #0.neg
    +IADD.s32 r5:t1, r2, 0x00000080 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r5, t1, @r7
}

clause_623:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FADD.f32 t1, r10, r8.neg
    *FMA.f32 r1:t0, r1, t1, r8
    +NOP t1
}

clause_625:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *FADD.f32 t0, r0, r4.neg
    +FRCP.f32 t1, r6
    *FMA.f32 r0:t0, t0, t1, #0.neg
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r9, r7.neg
    *FMA.f32 r0:t0, r0, t1, r7
    +NOP t1
    *NOP t0
    +IADD.s32 r4:t1, r2, 0x00000098 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r4, t1, @r4
}

clause_631:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +WMASK.subgroup8 r5:t1, 0xffffffff /* -nan */, fill:0
    *NOP t0
    +ISUB.s32 t1, #0.x, t1
    *LSHIFT_AND.i32 t0, r5, t1, #0
    +NOP t1
    *CLZ.u32 t0, t0
    +ISUB.s32 t1, 0x0000001f /* 0.000000 */, t
    *NOP t0
    +SWZ.v4i8 t1, t1.b0000
    *NOP t0
    +CLPER.i32.subgroup8.zero r5:t1, r4, t1
    *NOP t0
    +ICMP.i32.m1.eq t1, t1, r4
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_641
}

clause_638:
ds(0) nbb r_uncond tex td next_load dwb(0) 
{
    *NOP t0
    +MOV.i32 r4:t1, r5
    *NOP t0
    +TEXC.skip t1, r0, r1, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r4
    *NOP t0
    +JUMP t1, clause_643
}

clause_641:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_631
}

clause_643:
ds(0) nbb load td ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r0:t1, r2, 0x00000040 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r0, t1, @r0
}

clause_647:
ds(0) nbb r_uncond td next_atest dwb(6) 
{
    *FMA.f32 r1:t0, r4, r0, #0.neg
    +NOP t1
    *FMA.f32 r2:t0, r5, r0, #0.neg
    +NOP t1
    *FMA.f32 r3:t0, r6, r0, #0.neg
    +NOP t1
    *FMA.f32 r4:t0, r7, r0, #0.neg
    +JUMP t1, clause_654
}

clause_651:
ds(0) nbb r_uncond td ncph next_atest dwb(6) 
{
    *NOP t0
    +MOV.i32 r1:t1, r5
    *MOV.i32 r2:t0, r6
    +MOV.i32 r3:t1, r7
    *NOP t0
    +MOV.i32 r4:t1, r8
}

clause_654:
ds(0) nbb atest td ncph next_blend dwb(0, 6, 7) 
{
    *NOP t0
    +ATEST r60:t1, r60, r4, @r60
}

clause_655:
ds(0) eos blend td 
{
    *MOV.i32 r0:t0, r1
    +MOV.i32 r1:t1, r2
    *MOV.i32 r2:t0, r3
    +MOV.i32 r3:t1, r4
    *NOP t0
    +BLEND r48:t1, r60, blend_descriptor_0.x, blend_descriptor_0.y, @r0
}


