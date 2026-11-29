== vertex: position ==
clause_0:
ds(0) nbb ncph 
{
    *NOP t0
    +U16_TO_U32 r0:t1, r61
    *IMUL.i32 t0, t1, 0x0000aaab /* 0.000000 */
    +NOP t1
    *U16_TO_U32 r2:t0, r61.h1
    +U16_TO_U32 t1, t0.h1
    *IMUL.i32 t0, t0, 0x0000aaab /* 0.000000 */
    +IADD.s32 r1:t1, t, t1
    *NOP t0
    +U16_TO_U32 r3:t1, t1
    *NOP t0
    +U16_TO_U32 r1:t1, r1.h1
}

clause_5:
ds(0) nbb ncph next_load dwb(0) 
{
    *IMUL.i32 t0, r0, 0x0000aaaa /* 0.000000 */
    +IADD.s32 t1, t, r3
    *U16_TO_U32 t0, t1.h1
    +IADD.s32 t1, t, r1
    *IMUL.i32 t0, r2, 0x0000aaaa /* 0.000000 */
    +IADD.s32 t1, t, t1
    *RSHIFT_OR.i32 r0:t0, t1, #0, 0x00000002 /* 0.000000 */
    +U16_TO_U32 t1, t
    *IMUL.i32 r2:t0, t1, 0x000000a0 /* 0.000000 */
    +NOP t1
    *IMUL.i32 t0, r0, 0x00000006 /* 0.000000 */
    +U16_TO_U32 r3:t1, r0.h1
    *IMUL.i32 r0:t0, r0, 0x000000a0 /* 0.000000 */
    +ISUB.s32 r1:t1, r61, t0
    *NOP t0
    +ICMP.i32.m1.eq r4:t1, t1, 0x00000004 /* 0.000000 */
}

clause_12:
ds(0) nbb load ncph dwb(0) 
{
    *U16_TO_U32 t0, r2.h1
    +IADD.s32 r0:t1, u0.w0, r0
    *IMUL.i32 t0, r3, 0x000000a0 /* 0.000000 */
    +IADD.s32 r2:t1, t, t0
    *NOP t0
    +ICMP.i32.m1.eq r3:t1, r1, 0x00000001 /* 0.000000 */
    *U16_TO_U32 t0, r2.h1
    +IADD.s32 t1, #0.x, t
    *NOP t0
    +IADD.s32 r2:t1, u0.w1, t1
    *CSEL.i32.eq r3:t0, r3, #0, r4, r3
    +ICMP.u32.gt t1, u0.w0, r0
    *NOP t0
    +IADD.s32 r2:t1, t1, r2
    *NOP t0
    +LOAD.i128 t1, r0, t1, @r5
}

clause_18:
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

clause_22:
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

clause_29:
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

clause_33:
ds(0) nbb ncph 
{
    *FMA.f32 r0:t0, r9, r3, r7
    +NOP t1
    *FMA.f32 r2:t0, r8, r3, r6
    +NOP t1
    *FMA.f32 r0:t0, r11, r1, r0
    +NOP t1
}

clause_36:
ds(0) nbb ncph next_store dwb(0) 
{
    *FMA.f32 r1:t0, r10, r1, r2
    +NOP t1
    *MOV.i32 t0, #0
    +ICMP.i32.m1.ne r2:t1, u2.w0, t
    *FADD.f32 t0, u1.w1, r0.neg
    +MUX.i32 t1, r0, t, t1
    *FADD.f32 t0, u1.w0, r1.neg
    +FADD.f32 r0:t1, t1, t1
    *CSEL.i32.eq r1:t0, r2, #0, r1, t0
    +FRCP.f32 t1, u1.w1
    *FMA.f32 r0:t0, r0, t1, 0xbf800000 /* -1.000000 */
    +NOP t1
    *FADD.f32 t0, r1, r1
    +FRCP.f32 t1, u1.w0
    *FMA.f32 r1:t0, t0, t1, 0xbf800000 /* -1.000000 */
    +NOP t1
}

clause_42:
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
    +MOV.i32 r5:t1, u5.w1
    *MOV.i32 r4:t0, r0
    +MOV.i32 t1, 0x3f800000 /* 1.000000 */
    *MOV.i32 r3:t0, r1
    +MOV.i32 r6:t1, t1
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
    *U16_TO_U32 r2:t0, r61.h1
    +U16_TO_U32 t1, t0.h1
    *IMUL.i32 t0, t0, 0x0000aaab /* 0.000000 */
    +IADD.s32 r1:t1, t, t1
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
    *U16_TO_U32 t0, r0.h1
    +U16_TO_U32 t1, t0.h1
    *IMUL.i32 t0, t0, 0x000000a0 /* 0.000000 */
    +IADD.s32 r1:t1, t, t1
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
    *U16_TO_U32 t0, r1.h1
    +MUX.i32 r3:t1, t1, r3, r3
    *IMUL.i32 r4:t0, r0, 0x000000a0 /* 0.000000 */
    +IADD.s32 t1, 0x00000000 /* 0.000000 */, t0
    *NOP t0
    +IADD.s32 r1:t1, u0.w1, t1
    *NOP t0
    +IADD.s32 r4:t1, u0.w0, r4
    *NOP t0
    +ICMP.u32.gt t1, u0.w0, t1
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
    *MOV.i32 r7:t0, r1
    +MUX.i32 t1, 0x00000000 /* 0.000000 */, 0x3f800000 /* 1.000000 */, r2
    *FMA.f32 t0, r8, t1, r6
    +MOV.i32 r6:t1, t
    *NOP t0
    +ST_CVT.v2 t1, r3, r4, r5, @r6
}

clause_30:
ds(0) nbb attr ncph next_store dwb(0) 
{
    *NOP t0
    +LEA_ATTR_IMM.u32 t1, r61, r62, attribute_index:2, @r1
}

clause_31:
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
    *IMUL.i32 r3:t0, t1, 0x000000a0 /* 0.000000 */
    +U16_TO_U32 r4:t1, r2.h1
    *IMUL.i32 t0, r2, 0x000000a0 /* 0.000000 */
    +NOP t1
    *U16_TO_U32 t0, r3.h1
    +IADD.s32 r2:t1, u0.w0, t0
    *IMUL.i32 t0, r4, 0x000000a0 /* 0.000000 */
    +IADD.s32 r3:t1, t, t0
}

clause_5:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +ICMP.u32.gt r4:t1, u0.w0, r2
    *U16_TO_U32 t0, r3.h1
    +IADD.s32 t1, #0.x, t
    *NOP t0
    +IADD.s32 t1, u0.w1, t1
    *NOP t0
    +IADD.s32 r3:t1, r4, t1
    *NOP t0
    +IADD.s32 r4:t1, r2, 0x00000028 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r4, t1, @r4
}

clause_11:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r4, #0.x
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_104
}

clause_14:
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

clause_18:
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

clause_22:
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
    +FADD.f32.clamp_0_inf r7:t1, t, #0.x.neg
    *NOP t0
    +FADD.f32.clamp_0_inf r8:t1, r5, #0.x.neg
}

clause_27:
ds(0) nbb load ncph dwb(0) 
{
    *FMA.f32 t0, r7, r7, #0.neg
    +FMAX.f32 t1, r5, r6
    *FMA.f32 t0, r8, r8, t0
    +FMIN.f32 r5:t1, t1, #0.x
    *NOP t0
    +FRSQ.f32 t1, t0
    *NOP t0
    +FRCP.f32 t1, t1
    *FADD.f32 r5:t0, t1, r5
    +IADD.s32 r6:t1, r2, 0x0000002c /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r6, t1, @r6
}

clause_33:
ds(0) nbb r_uncond ncph next_load dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r6, #0.x
    *FADD.f32 r5:t0, r5, r9.neg
    +BRANCHZ.i16.eq t1, t1.h0, clause_41
}

clause_36:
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
    +JUMP t1, clause_81
}

clause_41:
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

clause_45:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r8:t1, r14, r12.neg
    *FADD.f32 r7:t0, r13, r11.neg
    +FADD.f32 r9:t1, r0, r11.neg
    *NOP t0
    +FADD.f32 r11:t1, r1, r12.neg
}

clause_48:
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
    +FRSQ.f32 r8:t1, t0
    *NOP t0
    +FMAX.f32 r9:t1, r13, 0x358637bd /* 0.000001 */
}

clause_54:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +FRCP.f32 r8:t1, r8
    *FMA.f32 r7:t0, r12, r7, #0.neg
    +FRCP.f32 t1, r9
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

clause_60:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *FADD.f32.clamp_0_1 r6:t0, r6, #0.neg
    +FADD.f32 t1, r13, r11.neg
    *FMA.f32 r7:t0, t0, t1, r11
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

clause_66:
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
    +BRANCHZ.i16.eq t1, t1.h0, clause_76
}

clause_73:
ds(0) nbb r_uncond tex dwb(0) 
{
    *NOP t0
    +MOV.i32 r11:t1, r9
    *NOP t0
    +TEXC.skip t1, r7, r6, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r11
    *NOP t0
    +JUMP t1, clause_78
}

clause_76:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_66
}

clause_78:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +MOV.i32 r6:t1, r11
    *MOV.i32 r7:t0, r12
    +MOV.i32 r8:t1, r13
    *NOP t0
    +MOV.i32 r9:t1, r14
}

clause_81:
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
    +BRANCHZ.i16.eq t1, t.h0, clause_89
}

clause_86:
ds(0) nbb r_uncond 
{
    *NOP t0
    +MOV.i32 r5:t1, r6
    *MOV.i32 r6:t0, r7
    +MOV.i32 r7:t1, r8
    *MOV.i32 r8:t0, r9
    +JUMP t1, clause_102
}

clause_89:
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

clause_93:
ds(0) nbb ncph 
{
    *FMA.f32 t0, r10, 0x3f000000 /* 0.500000 */.neg, r5.abs
    +FADD.f32.clamp_0_1 r10:t1, 0x3f000000 /* 0.500000 */, t.neg
    *FMA.f32 r5:t0, r14, t1.neg, 0x3f800000 /* 1.000000 */
    +NOP t1
}

clause_96:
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

clause_102:
ds(0) nbb r_uncond 
{
    *NOP t0
    +JUMP t1, clause_107
}

clause_104:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r5:t1, #0.x
    *MOV.i32 r6:t0, #0
    +MOV.i32 r7:t1, #0.x
    *NOP t0
    +MOV.i32 r8:t1, #0.x
}

clause_107:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r4, 0x00000001 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_180
}

clause_110:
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

clause_114:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r5:t1, r0, r5.neg
    *NOP t0
    +FADD.f32 r6:t1, r1, r6.neg
    *FADD.f32 r11:t0, t1.abs, #0.neg
    +FCMP.f32.ge.m1 r12:t1, t1, #0.x
    *NOP t0
    +MUX.i32 r13:t1, r5, t0, t1
    *CSEL.i32.eq r11:t0, r12, #0, r11, r5
    +FCMP.f32.ge.m1 t1, t.abs, 0x5d5e0b6b /* 999999984306749440.000000 */
    *NOP t0
    +MUX.i32 r14:t1, 0x3f800000 /* 1.000000 */, 0x3e800000 /* 0.250000 */, t1
    *FMA.f32 r11:t0, r11, t1, #0.neg
    +NOP t1
    *FMA.f32 r13:t0, r13, r14, #0.neg
    +NOP t1
}

clause_121:
ds(0) nbb ncph next_load dwb(0) 
{
    *FCMP.f32.eq.m1 t0, r6.abs, r5.abs
    +FRCP.f32 r11:t1, r11
    *FMA.f32 t0, r13.abs, t1.abs, #0.neg
    +MUX.i32 r13:t1, t, 0x3f800000 /* 1.000000 */, t0
    *NOP t0
    +FRCP.f32 t1, t1
    *FCMP.f32.ge.m1 r14:t0, 0x3f800000 /* 1.000000 */, r13
    +MUX.i32 r15:t1, t1, r13, t
    *FMA.f32 r48:t0, t1, t1, #0.neg
    +NOP t1
    *FMA.f32 t0, 0xbc46c6a5 /* -0.012132 */, t0, 0x3d5be101 /* 0.053681 */
    +NOP t1
    *FMA.f32 t0, t0, r48, 0xbdf0555d /* -0.117350 */
    +NOP t1
    *FMA.f32 r49:t0, t0, r48, 0x3e468bc1 /* 0.193892 */
    +NOP t1
}

clause_128:
ds(0) nbb load ncph dwb(0) 
{
    *FMA.f32 t0, r49, r48, 0xbeaa5476 /* -0.332676 */
    +NOP t1
    *FMA.f32 r48:t0, t0, r48, 0x3f7ffea5 /* 0.999979 */
    +NOP t1
    *NOP t0
    +MUX.i32 t1, 0xbfc90fdb /* -1.570796 */, 0x00000000 /* 0.000000 */, r14
    *FMA.f32 r14:t0, r15, r48, t1
    +NOP t1
    *NOP t0
    +IADD.s32 r9:t1, r2, 0x00000040 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *LSHIFT_AND.i32 r13:t0, r13, 0x80000000 /* -0.000000 */, #0
    +IADD.s32 t1, t1, r3
    *LSHIFT_AND.i32 r14:t0, r14, 0x7fffffff /* nan */, #0
    +LOAD.i64 t1, r9, t1, @r9
}

clause_136:
ds(0) nbb ncph 
{
    *LSHIFT_OR.i32 r13:t0, r14, r13, #0
    +NOP t1
    *NOP t0
    +MUX.i32 r12:t1, 0x00000000 /* 0.000000 */, 0x3f800000 /* 1.000000 */, r12
    *FMA.f32 r14:t0, r9, 0x3f22f98c /* 0.636620 */, 0x49400000 /* 786432.000000 */
    +FMIN.f32 t1, r5, r11
    *FMA.f32 t0, r12, 0x3fc90fdb /* 1.570796 */, r13
    +FCMP.f32.lt.m1 t1, t1, 0x00000000 /* 0.000000 */
    *FADD.f32 t0, t0.neg, #0.neg
    +MUX.i32 t1, t0, t, t1
    *FADD.f32 r15:t0, r14, 0x49400000 /* 786432.000000 */.neg
    +FADD.f32 r11:t1, t1, r9.neg
    *FMA.f32 r12:t0, t1, 0x3e22f983 /* 0.159155 */, #0.neg
    +FADD.f32 r13:t1, r9, r10
    *FMA.f32 r9:t0, r15, 0xbfc90fd0 /* -1.570795 */, r9
    +NOP t1
}

clause_144:
ds(0) nbb ncph 
{
    *FMA_RSCALE.f32 r48:t0, r9, r9, #0.neg, 0xffffffff /* -nan */
    +FROUND.f32.rtn t1, r12
    *FMA.f32 r11:t0, 0xc0c90fdb /* -6.283185 */, t1, r11
    +FSIN_TABLE.u6 r15:t1, r14
    *FMA.f32 r49:t0, r48, t1.neg, #0.neg
    +NOP t1
    *FMA.f32 r12:t0, r6, r6, #0.neg
    +FCOS_TABLE.u6 r14:t1, r14
    *FMA.f32.clamp_m1_1 r49:t0, r9, t1, r49
    +NOP t1
    *FMA.f32 r48:t0, r48, r14.neg, #0.neg
    +NOP t1
    *FMA.f32 r12:t0, r5, r5, r12
    +NOP t1
    *FMA.f32.clamp_m1_1 r9:t0, r9, r15.neg, r48
    +NOP t1
}

clause_150:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 t1, r49, r15
    *FMA.f32 r49:t0, t1, r7.neg, r5
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r9, r14
    *FMA.f32 r9:t0, t1, r7, r6
    +NOP t1
    *FMA.f32 r14:t0, r13, 0x3f22f98c /* 0.636620 */, 0x49400000 /* 786432.000000 */
    +NOP t1
    *FMA.f32 t0, r9, r9, #0.neg
    +NOP t1
    *FMA.f32 r9:t0, r49, r49, t0
    +FADD.f32 t1, r14, 0x49400000 /* 786432.000000 */.neg
    *FMA.f32 r13:t0, t1, 0xbfc90fd0 /* -1.570795 */, r13
    +NOP t1
}

clause_157:
ds(0) nbb ncph 
{
    *FMA_RSCALE.f32 r48:t0, r13, r13, #0.neg, 0xffffffff /* -nan */
    +FSIN_TABLE.u6 r15:t1, r14
    *FMA.f32 t0, t0, t1.neg, #0.neg
    +FCOS_TABLE.u6 r14:t1, r14
    *FMA.f32.clamp_m1_1 r49:t0, r13, t1, t0
    +NOP t1
    *FMA.f32 t0, r48, r14.neg, #0.neg
    +NOP t1
    *FMA.f32.clamp_m1_1 r13:t0, r13, r15.neg, t0
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r49, r15
    *FMA.f32 r5:t0, t1, r7.neg, r5
    +NOP t1
    *NOP t0
    +FADD.f32 r13:t1, r13, r14
}

clause_163:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 r6:t0, r13, r7, r6
    +NOP t1
    *NOP t0
    +FRSQ.f32 t1, r12
    *NOP t0
    +FRCP.f32 t1, t1
    *NOP t0
    +FADD.f32 r12:t1, t1, r7.neg
    *FMA.f32 t0, r6, r6, #0.neg
    +FMIN.f32 r7:t1, 0x40c90fdb /* 6.283185 */, r11
    *FMA.f32 t0, r5, r5, t0
    +FRSQ.f32 r6:t1, r9
    *NOP t0
    +FRSQ.f32 r5:t1, t0
    *NOP t0
    +FRCP.f32 r6:t1, r6
}

clause_169:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +FRCP.f32 t1, r5
    *NOP t0
    +FMIN.f32 r5:t1, r6, t1
    *FCMP.f32.ge.m1 t0, r10, r7
    +FADD.f32 t1, r12.abs, #0.x.neg
    *NOP t0
    +MUX.i32 r5:t1, r5, t1, t0
    *NOP t0
    +IADD.s32 r6:t1, r2, 0x00000050 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r6, t1, @r9
}

clause_175:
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
    +JUMP t1, clause_182
}

clause_180:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r9:t1, r5
    *NOP t0
    +MOV.i32 r5:t1, r8
}

clause_182:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r8:t0, r9
    +ICMP.i32.m1.eq t1, r4, 0x00000002 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_340
}

clause_185:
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

clause_189:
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
    +BRANCHZ.i16.eq t1, r12.h0, clause_199
}

clause_196:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +MOV.i32 r5:t1, #0.x
    *MOV.i32 r6:t0, #0
    +MOV.i32 r7:t1, #0.x
    *MOV.i32 r8:t0, #0
    +JUMP t1, clause_337
}

clause_199:
ds(0) nbb ncph next_load dwb(0) 
{
    *FADD.f32 t0, r0, r5.neg
    +FRCP.f32 t1, r6
    *FMA.f32 r14:t0, t0, t1, #0.neg
    +S32_TO_F32 t1, r11
    *NOP t0
    +FMIN.f32 r15:t1, t0, t1
}

clause_202:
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
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *RSHIFT_OR.i32 r48:t0, r15, #0, 0x0000001c /* 0.000000 */
    +LOAD.i64 t1, r12, t1, @r12
}

clause_209:
ds(0) nbb load ncph next_load dwb(0) 
{
    *ARSHIFT.i32 t0, r15, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r48, 0x00000004 /* 0.000000 */
    +NOP t1
    *NOP t0
    +IADD.s32 r48:t1, r13, t0
    *LSHIFT_OR.i32 r49:t0, r15, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r50:t1, r12, t
    *NOP t0
    +IADD.s32 r15:t1, r15, 0x00000001 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r12, r50
    *NOP t0
    +IADD.s32 t1, t1, r48
    *NOP t0
    +LOAD.i64 t1, r50, t1, @r50
}

clause_216:
ds(0) nbb load ncph dwb(0) 
{
    *RSHIFT_OR.i32 r48:t0, r15, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r15, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r48, 0x00000004 /* 0.000000 */
    +IADD.s32 r48:t1, r49, 0x00000010 /* 0.000000 */
    *NOP t0
    +IADD.s32 r15:t1, r13, t0
    *NOP t0
    +IADD.s32 r48:t1, r12, r48
    *NOP t0
    +ICMP.u32.gt t1, r12, t1
    *NOP t0
    +IADD.s32 t1, t1, r15
    *NOP t0
    +LOAD.i64 t1, r48, t1, @r48
}

clause_223:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r15:t1, r48, r50.neg
    *NOP t0
    +FADD.f32 r48:t1, r49, r51.neg
    *NOP t0
    +FADD.f32 r49:t1, r0, r50.neg
    *FMA.f32 r52:t0, r48, r48, #0.neg
    +FADD.f32 r50:t1, r1, r51.neg
    *FMA.f32 t0, t1, r48, #0.neg
    +NOP t1
    *FMA.f32 r51:t0, r49, r15, t0
    +NOP t1
    *FMA.f32 t0, r15, r15, r52
    +FMAX.f32 t1, t, 0x358637bd /* 0.000001 */
    *NOP t0
    +FRCP.f32 r52:t1, t1
}

clause_229:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32.clamp_0_1 r51:t0, r51, r52, #0.neg
    +NOP t1
    *FMA.f32 r15:t0, r15, t0.neg, r49
    +NOP t1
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
}

clause_235:
ds(0) nbb load ncph next_load dwb(0) 
{
    *ARSHIFT.i32 t0, r48, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r49, 0x00000004 /* 0.000000 */
    +NOP t1
    *NOP t0
    +IADD.s32 r49:t1, r13, t0
    *LSHIFT_OR.i32 r50:t0, r48, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r51:t1, r12, t
    *NOP t0
    +IADD.s32 r48:t1, r48, 0x00000001 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r12, r51
    *NOP t0
    +IADD.s32 t1, t1, r49
    *NOP t0
    +LOAD.i64 t1, r51, t1, @r51
}

clause_242:
ds(0) nbb load ncph dwb(0) 
{
    *RSHIFT_OR.i32 r49:t0, r48, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r48, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r49, 0x00000004 /* 0.000000 */
    +IADD.s32 r49:t1, r50, 0x00000010 /* 0.000000 */
    *NOP t0
    +IADD.s32 r48:t1, r13, t0
    *NOP t0
    +IADD.s32 r49:t1, r12, r49
    *NOP t0
    +ICMP.u32.gt t1, r12, t1
    *NOP t0
    +IADD.s32 t1, t1, r48
    *NOP t0
    +LOAD.i64 t1, r49, t1, @r48
}

clause_249:
ds(0) nbb ncph 
{
    *FADD.f32 r50:t0, r0, r51.neg
    +FADD.f32 r48:t1, r48, r51.neg
    *NOP t0
    +FADD.f32 r49:t1, r49, r52.neg
    *FMA.f32 r53:t0, t1, t1, #0.neg
    +FADD.f32 r51:t1, r1, r52.neg
    *FMA.f32 r52:t0, t1, r49, #0.neg
    +NOP t1
}

clause_252:
ds(0) nbb ncph 
{
    *FMA.f32 r52:t0, r50, r48, r52
    +NOP t1
    *FMA.f32 t0, r48, r48, r53
    +FMAX.f32 t1, t, 0x358637bd /* 0.000001 */
    *NOP t0
    +FRCP.f32 t1, t1
    *FMA.f32.clamp_0_1 r52:t0, r52, t1, #0.neg
    +NOP t1
    *FMA.f32 r48:t0, r48, t0.neg, r50
    +NOP t1
    *FMA.f32 t0, r49, r52.neg, r51
    +NOP t1
    *FMA.f32 r49:t0, t0, t0, #0.neg
    +FRSQ.f32 t1, r15
    *NOP t0
    +FRCP.f32 r15:t1, t1
}

clause_258:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 t0, r48, r48, r49
    +FMIN.f32 r15:t1, 0x4e6e6b28 /* 1000000000.000000 */, r15
    *NOP t0
    +FRSQ.f32 t1, t0
    *NOP t0
    +FRCP.f32 t1, t1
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
}

clause_265:
ds(0) nbb load ncph next_load dwb(0) 
{
    *ARSHIFT.i32 t0, r11, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r49, 0x00000004 /* 0.000000 */
    +NOP t1
    *NOP t0
    +IADD.s32 r49:t1, r13, t0
    *LSHIFT_OR.i32 r50:t0, r11, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r51:t1, r12, t
    *NOP t0
    +IADD.s32 r11:t1, r11, 0x00000001 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r12, r51
    *NOP t0
    +IADD.s32 t1, t1, r49
    *NOP t0
    +LOAD.i64 t1, r51, t1, @r51
}

clause_272:
ds(0) nbb load ncph dwb(0) 
{
    *RSHIFT_OR.i32 r49:t0, r11, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r11, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r49, 0x00000004 /* 0.000000 */
    +IADD.s32 r49:t1, r50, 0x00000010 /* 0.000000 */
    *NOP t0
    +IADD.s32 r11:t1, r13, t0
    *NOP t0
    +IADD.s32 r49:t1, r12, r49
    *NOP t0
    +ICMP.u32.gt t1, r12, t1
    *NOP t0
    +IADD.s32 t1, t1, r11
    *NOP t0
    +LOAD.i64 t1, r49, t1, @r49
}

clause_279:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r11:t1, r49, r51.neg
    *NOP t0
    +FADD.f32 r49:t1, r50, r52.neg
    *FMA.f32 r53:t0, t1, t1, #0.neg
    +FADD.f32 r50:t1, r0, r51.neg
    *NOP t0
    +FADD.f32 r51:t1, r1, r52.neg
}

clause_282:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 t0, r51, r49, #0.neg
    +NOP t1
    *FMA.f32 r52:t0, r50, r11, t0
    +NOP t1
    *FMA.f32 t0, r11, r11, r53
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

clause_288:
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

clause_294:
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
    +BRANCHZ.i16.eq t1, t1.h0, clause_302
}

clause_299:
ds(0) nbb r_uncond dwb(0) 
{
    *MOV.i32 r5:t0, r11
    +MOV.i32 r6:t1, r15
    *MOV.i32 r7:t0, r49
    +JUMP t1, clause_337
}

clause_302:
ds(0) nbb ncph next_load dwb(0) 
{
    *RSHIFT_OR.i32 r10:t0, r14, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r14, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 r10:t0, t0, r10, 0x00000004 /* 0.000000 */
    +NOP t1
}

clause_306:
ds(0) nbb load ncph next_load dwb(0) 
{
    *RSHIFT_OR.i32 r50:t0, r48, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *NOP t0
    +IADD.s32 r7:t1, r7, 0xffffffff /* -nan */
    *ARSHIFT.i32 t0, r48, #0, 0x0000001f /* 0.000000 */
    +IADD.s32 r10:t1, r13, r10
    *LSHIFT_OR.i32 t0, t0, r50, 0x00000004 /* 0.000000 */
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

clause_313:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +S32_TO_F32 t1, r7
    *FMA.f32 r6:t0, r6, t1, r5
    +NOP t1
    *NOP t0
    +IADD.s32 t1, r14, 0x00000010 /* 0.000000 */
    *NOP t0
    +IADD.s32 r14:t1, r12, t1
    *NOP t0
    +ICMP.u32.gt t1, r12, t1
    *NOP t0
    +IADD.s32 r12:t1, t1, r13
    *NOP t0
    +FMAX.f32 r10:t1, r0, r50
    *NOP t0
    +LOAD.i64 t1, r14, r12, @r12
}

clause_319:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FMIN.f32 r10:t1, r10, r12
    *FADD.f32 t0, r12, r50.neg
    +FMAX.f32 t1, t, 0x358637bd /* 0.000001 */
    *FADD.f32 t0, r10, r50.neg
    +FRCP.f32 t1, t1
    *FMA.f32 r10:t0, t0, t1, #0.neg
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r13, r51.neg
    *FMA.f32 r10:t0, r10, t1, r51
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r1, r9.neg
    *NOP t0
    +FADD.f32.clamp_0_1 r9:t1, 0x3f000000 /* 0.500000 */, t1.neg
}

clause_325:
ds(0) nbb load ncph dwb(0) 
{
    *FADD.f32 r5:t0, r5, r0.neg
    +FADD.f32 r6:t1, r0, r6.neg
    *FADD.f32 t0, r10, r1.neg
    +FADD.f32.clamp_0_1 t1, 0x3f000000 /* 0.500000 */, t.neg
    *FMA.f32 t0, t1, r9, #0.neg
    +FADD.f32.clamp_0_1 t1, 0x3f000000 /* 0.500000 */, r5.neg
    *FMA.f32 t0, t0, t1, #0.neg
    +FADD.f32.clamp_0_1 t1, 0x3f000000 /* 0.500000 */, r6.neg
    *FMA.f32 r5:t0, t0, t1, #0.neg
    +IADD.s32 r6:t1, r2, 0x00000060 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r6, t1, @r50
}

clause_331:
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

clause_337:
ds(0) nbb r_uncond 
{
    *NOP t0
    +MOV.i32 r9:t1, r5
    *MOV.i32 r5:t0, r8
    +JUMP t1, clause_341
}

clause_340:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r9:t1, r8
}

clause_341:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r8:t0, r9
    +ICMP.i32.m1.eq t1, r4, 0x00000003 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_391
}

clause_344:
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

clause_348:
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

clause_352:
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
}

clause_356:
ds(0) nbb ncph 
{
    *FADD.f32 r6:t0, r1, r10.neg
    +FRCP.f32 t1, r12
    *FMA.f32 r8:t0, t0, t1, #0.neg
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r51, r49.neg
    *FMA.f32 r7:t0, r8, t1, r49
    +NOP t1
    *NOP t0
    +FADD.f32 r8:t1, r0, r9.neg
    *FMA.f32 r6:t0, r12, 0x3f000000 /* 0.500000 */.neg, r6
    +FRCP.f32 t1, r11
    *FMA.f32 r10:t0, r8, t1, #0.neg
    +NOP t1
    *NOP t0
    +FADD.f32 r9:t1, r50, r48.neg
}

clause_362:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 r9:t0, r10, r9, r48
    +NOP t1
    *FMA.f32 t0, r12, 0x3f000000 /* 0.500000 */.neg, r6.abs
    +FADD.f32 r6:t1, t, r5
    *FMA.f32 t0, r11, 0x3f000000 /* 0.500000 */.neg, r8
    +FADD.f32.clamp_0_inf r10:t1, t1, 0x00000000 /* 0.000000 */.neg
    *FMA.f32 t0, r11, 0x3f000000 /* 0.500000 */.neg, t0.abs
    +FADD.f32 r8:t1, t, r5
    *FMA.f32 t0, r10, r10, #0.neg
    +FADD.f32.clamp_0_inf t1, t1, #0.x.neg
    *FMA.f32 r10:t0, t1, t1, t0
    +NOP t1
    *NOP t0
    +FMAX.f32 t1, r8, r6
    *NOP t0
    +FMIN.f32 r6:t1, t1, #0.x
}

clause_368:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *NOP t0
    +FRSQ.f32 t1, r10
    *NOP t0
    +FRCP.f32 t1, t1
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

clause_375:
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
    +BRANCHZ.i16.eq t1, t1.h0, clause_385
}

clause_382:
ds(0) nbb r_uncond tex dwb(0) 
{
    *NOP t0
    +TEXC.skip t1, r9, r7, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r6
    *NOP t0
    +JUMP t1, clause_387
}

clause_385:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_375
}

clause_387:
ds(0) nbb r_uncond 
{
    *FMA.f32 r10:t0, r6, r5, #0.neg
    +NOP t1
    *FMA.f32 r6:t0, r7, r5, #0.neg
    +NOP t1
    *FMA.f32 r7:t0, r8, r5, #0.neg
    +NOP t1
    *FMA.f32 r5:t0, r9, r5, #0.neg
    +JUMP t1, clause_392
}

clause_391:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r10:t1, r8
}

clause_392:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r4, 0x00000004 /* 0.000000 */
    *MOV.i32 r8:t0, r10
    +BRANCHZ.i16.eq t1, t1.h0, clause_556
}

clause_395:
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

clause_399:
ds(0) nbb r_uncond load ncph 
{
    *NOP t0
    +IADD.s32 r5:t1, r2, 0x00000090 /* 0.000000 */
    *MOV.i32 r9:t0, #0
    +ICMP.u32.gt t1, r2, t1
    *MOV.i32 r10:t0, #0
    +IADD.s32 t1, t1, r3
    *MOV.i32 r11:t0, #0
    +LOAD.i64 t1, r5, t1, @r7
    *MOV.i32 r12:t0, #0
    +F32_TO_S32.rtz r5:t1, r6
    *NOP t0
    +MOV.i32 r6:t1, #0.x
}

clause_404:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +ICMP.s32.m1.gt t1, r5, r6
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_409
}

clause_407:
ds(0) nbb 
{
    *NOP t0
    +JUMP t1, clause_411
}

clause_409:
ds(0) nbb r_uncond next_load dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_495
}

clause_411:
ds(0) nbb ncph next_load dwb(0) 
{
    *LSHIFT_OR.i32 r13:t0, r6, #0, 0x00000001 /* 0.000000 */
    +NOP t1
}

clause_413:
ds(0) nbb load ncph dwb(0) 
{
    *RSHIFT_OR.i32 r14:t0, r13, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r13, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r14, 0x00000004 /* 0.000000 */
    +NOP t1
    *NOP t0
    +IADD.s32 r14:t1, r8, t0
    *LSHIFT_OR.i32 r15:t0, r6, #0, 0x00000005 /* 0.000000 */
    +IADD.s32 r48:t1, r7, t
    *NOP t0
    +ICMP.u32.gt t1, r7, t1
    *NOP t0
    +IADD.s32 t1, t1, r14
    *NOP t0
    +LOAD.i128 t1, r48, t1, @r48
}

clause_420:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FADD.f32 r14:t1, r48, r0.neg
    *NOP t0
    +FADD.f32 r48:t1, r49, r1.neg
}

clause_422:
ds(0) nbb load ncph dwb(0) 
{
    *FADD.f32 r49:t0, r50, r0.neg
    +IADD.s32 r13:t1, r13, 0x00000001 /* 0.000000 */
    *NOP t0
    +FADD.f32 r50:t1, r51, r1.neg
    *RSHIFT_OR.i32 r51:t0, r13, #0, 0x0000001c /* 0.000000 */
    +IADD.s32 t1, r15, 0x00000010 /* 0.000000 */
    *ARSHIFT.i32 t0, r13, #0, 0x0000001f /* 0.000000 */
    +IADD.s32 r15:t1, r7, t1
    *LSHIFT_OR.i32 t0, t0, r51, 0x00000004 /* 0.000000 */
    +IADD.s32 r13:t1, r8, t
    *NOP t0
    +ICMP.u32.gt t1, r7, r15
    *NOP t0
    +IADD.s32 t1, t1, r13
    *NOP t0
    +LOAD.i64 t1, r15, t1, @r51
}

clause_429:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r13:t1, r51, r0.neg
    *FADD.f32 r15:t0, r52, r1.neg
    +FCMP.f32.lt.m1 t1, #0.x, r48
    *FCMP.f32.lt.m1 t0, #0, r50
    +MUX.i32 t1, 0x00000000 /* 0.000000 */, 0x00000002 /* 0.000000 */, t1
    *CSEL.i32.eq t0, t0, #0, #0, 0x00000004 /* 0.000000 */
    +IADD.s32 r51:t1, t1, t
    *NOP t0
    +FCMP.f32.lt.m1 r52:t1, #0.x, r15
}

clause_434:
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

clause_441:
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
    *RSHIFT_OR.i32 r51:t0, 0x00002e74 /* 0.000000 */, #0, r51
    +FADD.f32 t1, r50, r53
    *FMA.f32 r53:t0, t1, r55, #0.neg
    +NOP t1
    *NOP t0
    +FCMP.f32.lt.m1 r55:t1, r15.abs, 0x37800000 /* 0.000015 */
}

clause_447:
ds(0) nbb ncph 
{
    *NOP t0
    +MUX.i32 r54:t1, r54, r52, r55
    *NOP t0
    +MUX.i32 r52:t1, r53, r52, r55
    *FMA.f32 t0, 0xc0000000 /* -2.000000 */, r49, r14
    +FADD.f32 r55:t1, r14, r49.neg
    *FADD.f32 r53:t0, t0, r13
    +FADD.f32 r56:t1, t1, t1
    *FMA.f32 t0, t0, r54, t1.neg
    +NOP t1
    *FMA.f32 r54:t0, t0, r54, r14
    +NOP t1
    *FMA.f32 r56:t0, r53, r52, r56.neg
    +NOP t1
    *FMA.f32.clamp_0_1 r57:t0, r54.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +NOP t1
}

clause_454:
ds(0) nbb ncph 
{
    *FMA.f32 r52:t0, r56, r52, r14
    +NOP t1
    *LSHIFT_AND.i32 t0, 0x00000001 /* 0.000000 */, r51, #0
    +ICMP.i32.m1.ne r58:t1, t, 0x00000000 /* 0.000000 */
    *LSHIFT_AND.i32 r51:t0, r51, 0x00000003 /* 0.000000 */, #0
    +FCMP.f32.lt.m1 t1, 0x00000000 /* 0.000000 */, r49
    *CSEL.i32.eq r49:t0, t1, #0, #0, 0x00000004 /* 0.000000 */
    +FADD.f32.clamp_0_1 t1, r54, 0x3f000000 /* 0.500000 */
    *NOP t0
    +MUX.i32 r54:t1, #0.x, t1, r58
    *FADD.f32.clamp_0_1 r56:t0, r52, 0x3f000000 /* 0.500000 */
    +FMAX.f32 t1, r12, r57
    *NOP t0
    +MUX.i32 r57:t1, r12, t1, r58
    *NOP t0
    +ICMP.u32.m1.gt r58:t1, r51, 0x00000001 /* 0.000000 */
}

clause_461:
ds(0) nbb ncph 
{
    *FADD.f32 t0, r54, r56.neg
    +MUX.i32 r54:t1, r54, t, r58
    *FCMP.f32.lt.m1 r13:t0, #0, r13
    +FCMP.f32.lt.m1 t1, #0.x, r14
    *CSEL.i32.eq t0, t1, #0, #0, 0x00000002 /* 0.000000 */
    +IADD.s32 t1, t, r49
    *CSEL.i32.eq t0, r13, #0, #0, 0x00000008 /* 0.000000 */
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

clause_468:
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

clause_474:
ds(0) nbb ncph 
{
    *FMA.f32.clamp_0_1 r52:t0, r52.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +FADD.f32 r49:t1, r50, r50
    *FMA.f32 t0, r15, r55, t1.neg
    +NOP t1
    *FMA.f32 r50:t0, t0, r55, r48
    +NOP t1
    *FMA.f32 t0, r15, r14, r49.neg
    +NOP t1
    *FMA.f32 r14:t0, t0, r14, r48
    +NOP t1
    *NOP t0
    +IADD.s32 r6:t1, r6, 0x00000001 /* 0.000000 */
    *FMA.f32.clamp_0_1 r53:t0, r50.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +FMAX.f32 t1, r57, r52
    *NOP t0
    +MUX.i32 r52:t1, r57, t1, r58
}

clause_481:
ds(0) nbb ncph 
{
    *NOP t0
    +ICMP.i32.m1.eq r51:t1, r51, #0.x
    *NOP t0
    +MUX.i32 r54:t1, r54, #0.x, t1
    *NOP t0
    +MUX.i32 r12:t1, r52, r12, r51
    *RSHIFT_OR.i32 r13:t0, 0x00002e74 /* 0.000000 */, #0, r13
    +FADD.f32.clamp_0_1 r50:t1, r50, 0x3f000000 /* 0.500000 */
    *LSHIFT_AND.i32 t0, 0x00000001 /* 0.000000 */, t0, #0
    +ICMP.i32.m1.ne r55:t1, t, 0x00000000 /* 0.000000 */
    *NOP t0
    +MUX.i32 r50:t1, #0.x, r50, t1
    *FADD.f32.clamp_0_1 r15:t0, r14, 0x3f000000 /* 0.500000 */
    +FMAX.f32 t1, r10, r53
    *NOP t0
    +MUX.i32 r53:t1, r10, t1, r55
}

clause_488:
ds(0) nbb r_uncond 
{
    *LSHIFT_AND.i32 r13:t0, r13, 0x00000003 /* 0.000000 */, #0
    +ICMP.u32.m1.gt r48:t1, t, 0x00000001 /* 0.000000 */
    *FADD.f32 t0, r50, r15.neg
    +MUX.i32 r15:t1, r50, t, t1
    *FMA.f32.clamp_0_1 t0, r14.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +FMAX.f32 t1, r53, t
    *NOP t0
    +MUX.i32 r14:t1, r53, t1, r48
    *FADD.f32 r11:t0, r11, r54
    +ICMP.i32.m1.eq r13:t1, r13, #0.x
    *NOP t0
    +MUX.i32 r15:t1, r15, #0.x, t1
    *NOP t0
    +MUX.i32 r10:t1, r14, r10, r13
    *FADD.f32 r9:t0, r9, r15.neg
    +JUMP t1, clause_404
}

clause_495:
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

clause_501:
ds(0) nbb r_uncond ncph next_load dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r6, #0.x
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_511
}

clause_504:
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

clause_508:
ds(0) nbb r_uncond 
{
    *NOP t0
    +MOV.i32 r6:t1, r12
    *MOV.i32 r7:t0, r13
    +MOV.i32 r8:t1, r14
    *MOV.i32 r10:t0, r15
    +JUMP t1, clause_551
}

clause_511:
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

clause_515:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r8:t1, r15, r13.neg
    *FADD.f32 r7:t0, r14, r12.neg
    +FADD.f32 r10:t1, r0, r12.neg
    *NOP t0
    +FADD.f32 r12:t1, r1, r13.neg
}

clause_518:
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
    +FRSQ.f32 r8:t1, t0
    *NOP t0
    +FMAX.f32 r10:t1, r14, 0x358637bd /* 0.000001 */
}

clause_524:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +FRCP.f32 r8:t1, r8
    *FMA.f32 r7:t0, r13, r7, #0.neg
    +FRCP.f32 t1, r10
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

clause_530:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *FADD.f32.clamp_0_1 r6:t0, r6, #0.neg
    +FADD.f32 t1, r14, r12.neg
    *FMA.f32 r7:t0, t0, t1, r12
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

clause_536:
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
    +BRANCHZ.i16.eq t1, t1.h0, clause_546
}

clause_543:
ds(0) nbb r_uncond tex dwb(0) 
{
    *NOP t0
    +MOV.i32 r12:t1, r10
    *NOP t0
    +TEXC.skip t1, r7, r6, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r12
    *NOP t0
    +JUMP t1, clause_548
}

clause_546:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_536
}

clause_548:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r6:t1, r12
    *MOV.i32 r7:t0, r13
    +MOV.i32 r8:t1, r14
    *NOP t0
    +MOV.i32 r10:t1, r15
}

clause_551:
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
    +JUMP t1, clause_557
}

clause_556:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r9:t1, r8
}

clause_557:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r8:t0, r9
    +ICMP.i32.m1.eq t1, r4, 0x00000005 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_589
}

clause_560:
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

clause_564:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +FADD.f32 r6:t1, r1, r6.neg
    *NOP t0
    +FADD.f32 r5:t1, r0, r5.neg
    *NOP t0
    +FADD.f32 r6:t1, r6.abs, r8.neg
    *FADD.f32 r5:t0, r5.abs, r7.neg
    +IADD.s32 r7:t1, r2, 0x00000040 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i64 t1, r7, t1, @r7
}

clause_570:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r6:t1, r6, r7
    *NOP t0
    +FADD.f32 r5:t1, r5, r7
}

clause_572:
ds(0) nbb ncph next_load dwb(0) 
{
    *FADD.f32.clamp_0_inf t0, r6, #0.neg
    +FADD.f32.clamp_0_inf r10:t1, r5, #0.x.neg
    *FMA.f32 t0, t0, t0, #0.neg
    +FMAX.f32 t1, r5, r6
    *FMA.f32 t0, r10, r10, t0
    +FMIN.f32 r5:t1, t1, #0.x
    *NOP t0
    +FRSQ.f32 t1, t0
    *NOP t0
    +FRCP.f32 t1, t1
    *FADD.f32 t0, t1, r5
    +FMAX.f32 t1, r8, 0x358637bd /* 0.000001 */
    *FADD.f32 r5:t0, t0, r7.neg
    +FRCP.f32 t1, t1
    *FMA.f32.clamp_0_1 r6:t0, t0, t1.neg, 0x3f000000 /* 0.500000 */
    +NOP t1
}

clause_578:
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

clause_585:
ds(0) nbb r_uncond 
{
    *FMA.f32 r9:t0, r9, r5, #0.neg
    +NOP t1
    *FMA.f32 r8:t0, r8, r5, #0.neg
    +NOP t1
    *FMA.f32 r10:t0, r7, r5, #0.neg
    +NOP t1
    *FMA.f32 r11:t0, r6, r5, #0.neg
    +JUMP t1, clause_592
}

clause_589:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r11:t1, r8
    *MOV.i32 r10:t0, r6
    +MOV.i32 r9:t1, r5
    *NOP t0
    +MOV.i32 r8:t1, r7
}

clause_592:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r5:t0, r11
    +MOV.i32 r6:t1, r10
    *MOV.i32 r7:t0, r8
    +ICMP.i32.m1.eq t1, r4, 0x00000006 /* 0.000000 */
    *MOV.i32 r8:t0, r9
    +BRANCHZ.i16.eq t1, t1.h0, clause_631
}

clause_595:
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

clause_599:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +FADD.f32 r1:t1, r1, r5.neg
    *FADD.f32 r0:t0, r0, r4.neg
    +FRCP.f32 t1, r7
    *FMA.f32 r1:t0, r1, t1, #0.neg
    +FRCP.f32 t1, r6
    *FMA.f32 r0:t0, r0, t1, #0.neg
    +IADD.s32 r5:t1, r2, 0x00000080 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r5, t1, @r7
}

clause_605:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *NOP t0
    +FADD.f32 t1, r10, r8.neg
    *FMA.f32 r1:t0, r1, t1, r8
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

clause_611:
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
    +BRANCHZ.i16.eq t1, t1.h0, clause_621
}

clause_618:
ds(0) nbb r_uncond tex td next_load dwb(0) 
{
    *NOP t0
    +MOV.i32 r4:t1, r5
    *NOP t0
    +TEXC.skip t1, r0, r1, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r4
    *NOP t0
    +JUMP t1, clause_623
}

clause_621:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_611
}

clause_623:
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

clause_627:
ds(0) nbb r_uncond td next_atest dwb(6) 
{
    *FMA.f32 r1:t0, r4, r0, #0.neg
    +NOP t1
    *FMA.f32 r2:t0, r5, r0, #0.neg
    +NOP t1
    *FMA.f32 r3:t0, r6, r0, #0.neg
    +NOP t1
    *FMA.f32 r4:t0, r7, r0, #0.neg
    +JUMP t1, clause_634
}

clause_631:
ds(0) nbb r_uncond td ncph next_atest dwb(6) 
{
    *NOP t0
    +MOV.i32 r1:t1, r5
    *MOV.i32 r2:t0, r6
    +MOV.i32 r3:t1, r7
    *NOP t0
    +MOV.i32 r4:t1, r8
}

clause_634:
ds(0) nbb atest td ncph next_blend dwb(0, 6, 7) 
{
    *NOP t0
    +ATEST r60:t1, r60, r4, @r60
}

clause_635:
ds(0) eos blend td 
{
    *MOV.i32 r0:t0, r1
    +MOV.i32 r1:t1, r2
    *MOV.i32 r2:t0, r3
    +MOV.i32 r3:t1, r4
    *NOP t0
    +BLEND r48:t1, r60, blend_descriptor_0.x, blend_descriptor_0.y, @r0
}


