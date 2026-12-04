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
}

clause_22:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq r5:t1, r1, 0x00000002 /* 0.000000 */
    *NOP t0
    +ICMP.i32.m1.eq t1, r1, 0x00000003 /* 0.000000 */
    *CSEL.i32.eq t0, r5, #0, t1, r5
    +MUX.i32 t1, r4, t, t
    *NOP t0
    +MUX.i32 t1, 0x00000000 /* 0.000000 */, 0x3f800000 /* 1.000000 */, t1
    *FMA.f32 r1:t0, r8, t1, r6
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
    *NOP t0
    +MUX.i32 t1, t1, r3, r3
    *NOP t0
    +MUX.i32 t1, 0x00000000 /* 0.000000 */, 0x3f800000 /* 1.000000 */, t1
    *FMA.f32 r1:t0, r9, t1, r7
    +ICMP.i32.m1.eq r3:t1, r2, 0x00000001 /* 0.000000 */
    *NOP t0
    +ICMP.i32.m1.eq t1, r2, 0x00000004 /* 0.000000 */
    *NOP t0
    +MUX.i32 t1, t1, r3, r3
    *CSEL.i32.eq r2:t0, t1, #0, r5, t1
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
    +BRANCHZ.i16.eq t1, t1.h0, clause_103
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
    +FADD.f32 t1, r0, r5.neg
    *FADD.f32 t0, r1, r6.neg
    +FADD.f32 t1, t1.abs, r7.neg
    *FADD.f32 t0, t0.abs, r8.neg
    +FADD.f32 r5:t1, t1, r9
    *FADD.f32 r6:t0, t0, r9
    +FADD.f32.clamp_0_inf r7:t1, t, #0.x.neg
    *NOP t0
    +FADD.f32.clamp_0_inf r8:t1, r5, #0.x.neg
}

clause_26:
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

clause_32:
ds(0) nbb r_uncond ncph next_load dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r6, #0.x
    *FADD.f32 r5:t0, r5, r9.neg
    +BRANCHZ.i16.eq t1, t1.h0, clause_40
}

clause_35:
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
    +JUMP t1, clause_80
}

clause_40:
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

clause_44:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r7:t1, r13, r11.neg
    *NOP t0
    +FADD.f32 r9:t1, r0, r11.neg
}

clause_46:
ds(0) nbb ncph next_load dwb(0) 
{
    *FADD.f32 r8:t0, r14, r12.neg
    +FADD.f32 r11:t1, r1, r12.neg
    *FMA.f32 t0, t1, t0, #0.neg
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
}

clause_52:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +FMAX.f32 r9:t1, r13, 0x358637bd /* 0.000001 */
    *NOP t0
    +FRCP.f32 r8:t1, r8
    *FMA.f32 r7:t0, r12, r7, #0.neg
    +FRCP.f32 t1, r9
    *FMA.f32 t0, r8, t1, #0.neg
    +ICMP.i32.m1.eq t1, r6, 0x00000001 /* 0.000000 */
    *CSEL.i32.eq r6:t0, t1, #0, t0, r7
    +IADD.s32 r7:t1, r2, 0x00000080 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r7, t1, @r11
}

clause_59:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *FADD.f32.clamp_0_1 r6:t0, r6, #0.neg
    +FADD.f32 t1, r13, r11.neg
    *FMA.f32 r7:t0, t0, t1, r11
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r14, r12.neg
    *FMA.f32 r6:t0, r6, t1, r12
    +IADD.s32 r8:t1, r2, 0x00000098 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r8, t1, @r8
}

clause_65:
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
    +BRANCHZ.i16.eq t1, t1.h0, clause_75
}

clause_72:
ds(0) nbb r_uncond tex dwb(0) 
{
    *NOP t0
    +MOV.i32 r11:t1, r9
    *NOP t0
    +TEXC.skip t1, r7, r6, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r11
    *NOP t0
    +JUMP t1, clause_77
}

clause_75:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_65
}

clause_77:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +MOV.i32 r6:t1, r11
    *MOV.i32 r7:t0, r12
    +MOV.i32 r8:t1, r13
    *NOP t0
    +MOV.i32 r9:t1, r14
}

clause_80:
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
    +BRANCHZ.i16.eq t1, t.h0, clause_88
}

clause_85:
ds(0) nbb r_uncond 
{
    *NOP t0
    +MOV.i32 r5:t1, r6
    *MOV.i32 r6:t0, r7
    +MOV.i32 r7:t1, r8
    *MOV.i32 r8:t0, r9
    +JUMP t1, clause_101
}

clause_88:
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

clause_92:
ds(0) nbb ncph 
{
    *FMA.f32 t0, r10, 0x3f000000 /* 0.500000 */.neg, r5.abs
    +FADD.f32.clamp_0_1 r10:t1, 0x3f000000 /* 0.500000 */, t.neg
    *FMA.f32 r5:t0, r14, t1.neg, 0x3f800000 /* 1.000000 */
    +NOP t1
}

clause_95:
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

clause_101:
ds(0) nbb r_uncond 
{
    *NOP t0
    +JUMP t1, clause_106
}

clause_103:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r5:t1, #0.x
    *MOV.i32 r6:t0, #0
    +MOV.i32 r7:t1, #0.x
    *NOP t0
    +MOV.i32 r8:t1, #0.x
}

clause_106:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r4, 0x00000001 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_172
}

clause_109:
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

clause_113:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r5:t1, r0, r5.neg
    *FADD.f32 r6:t0, r1, r6.neg
    +FADD.f32 r11:t1, t.abs, #0.x.neg
    *FCMP.f32.ge.m1 r12:t0, t0, #0
    +MUX.i32 r13:t1, r5, t1, t
    *CSEL.i32.eq r11:t0, t0, #0, r11, r5
    +FCMP.f32.ge.m1 t1, t.abs, 0x5d5e0b6b /* 999999984306749440.000000 */
    *NOP t0
    +MUX.i32 r14:t1, 0x3f800000 /* 1.000000 */, 0x3e800000 /* 0.250000 */, t1
    *FMA.f32 r11:t0, r11, t1, #0.neg
    +NOP t1
    *FMA.f32 r13:t0, r13, r14, #0.neg
    +NOP t1
}

clause_119:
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
    *LSHIFT_AND.i32 r13:t0, r13, 0x80000000 /* -0.000000 */, #0
    +NOP t1
    *FMA.f32 r49:t0, 0xbc46c6a5 /* -0.012132 */, r48, 0x3d5be101 /* 0.053681 */
    +NOP t1
    *NOP t0
    +MUX.i32 r12:t1, 0x00000000 /* 0.000000 */, 0x3f800000 /* 1.000000 */, r12
}

clause_126:
ds(0) nbb load ncph dwb(0) 
{
    *FMA.f32 t0, r49, r48, 0xbdf0555d /* -0.117350 */
    +IADD.s32 r9:t1, r2, 0x00000040 /* 0.000000 */
    *FMA.f32 r49:t0, t0, r48, 0x3e468bc1 /* 0.193892 */
    +ICMP.u32.gt r10:t1, r2, t1
    *NOP t0
    +MUX.i32 r14:t1, 0xbfc90fdb /* -1.570796 */, 0x00000000 /* 0.000000 */, r14
    *FMA.f32 t0, r49, r48, 0xbeaa5476 /* -0.332676 */
    +MOV.i32 r5:t1, r5
    *FMA.f32 t0, t0, r48, 0x3f7ffea5 /* 0.999979 */
    +FMIN.f32 t1, t1, r11
    *FMA.f32 t0, r15, t0, r14
    +FCMP.f32.lt.m1 r11:t1, t1, #0.x
    *LSHIFT_AND.i32 t0, t0, 0x7fffffff /* nan */, #0
    +IADD.s32 t1, r10, r3
    *LSHIFT_OR.i32 r13:t0, t0, r13, #0
    +LOAD.i64 t1, r9, t1, @r9
}

clause_134:
ds(0) nbb ncph 
{
    *FMA.f32 r14:t0, r9, 0x3f22f98c /* 0.636620 */, 0x49400000 /* 786432.000000 */
    +FADD.f32 r15:t1, t, 0x49400000 /* 786432.000000 */.neg
    *FMA.f32 t0, r12, 0x3fc90fdb /* 1.570796 */, r13
    +FADD.f32 t1, t.neg, 0x00000000 /* 0.000000 */.neg
    *CSEL.i32.eq t0, r11, #0, t0, t1
    +FADD.f32 r11:t1, t, r9.neg
    *FMA.f32 r12:t0, t1, 0x3e22f983 /* 0.159155 */, #0.neg
    +FADD.f32 r13:t1, r9, r10
    *FMA.f32 r9:t0, r15, 0xbfc90fd0 /* -1.570795 */, r9
    +NOP t1
    *FMA_RSCALE.f32 r48:t0, t0, t0, #0.neg, 0xffffffff /* -nan */
    +FROUND.f32.rtn t1, r12
    *FMA.f32 r11:t0, 0xc0c90fdb /* -6.283185 */, t1, r11
    +NOP t1
    *NOP t0
    +FSIN_TABLE.u6 r15:t1, r14
}

clause_142:
ds(0) nbb ncph 
{
    *FMA.f32 r49:t0, r48, r15.neg, #0.neg
    +NOP t1
    *FMA.f32 r12:t0, r6, r6, #0.neg
    +FCOS_TABLE.u6 r14:t1, r14
    *FMA.f32.clamp_m1_1 r49:t0, r9, t1, r49
    +NOP t1
    *FMA.f32 r12:t0, r5, r5, r12
    +NOP t1
    *FMA.f32 t0, r48, r14.neg, #0.neg
    +MOV.i32 t1, r49
    *FMA.f32.clamp_m1_1 r9:t0, r9, r15.neg, t0
    +FADD.f32 t1, t1, r15
    *FMA.f32 r49:t0, t1, r7.neg, r5
    +NOP t1
    *NOP t0
    +FADD.f32 r9:t1, r9, r14
}

clause_148:
ds(0) nbb ncph 
{
    *FMA.f32 r9:t0, r9, r7, r6
    +NOP t1
    *FMA.f32 r14:t0, r13, 0x3f22f98c /* 0.636620 */, 0x49400000 /* 786432.000000 */
    +NOP t1
    *FMA.f32 t0, r9, r9, #0.neg
    +NOP t1
    *FMA.f32 r9:t0, r49, r49, t0
    +FADD.f32 t1, r14, 0x49400000 /* 786432.000000 */.neg
    *FMA.f32 r13:t0, t1, 0xbfc90fd0 /* -1.570795 */, r13
    +NOP t1
    *FMA_RSCALE.f32 r48:t0, t0, t0, #0.neg, 0xffffffff /* -nan */
    +FSIN_TABLE.u6 r15:t1, r14
    *FMA.f32 t0, t0, t1.neg, #0.neg
    +FCOS_TABLE.u6 r14:t1, r14
    *FMA.f32.clamp_m1_1 r49:t0, r13, t1, t0
    +NOP t1
}

clause_155:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 t0, r48, r14.neg, #0.neg
    +MOV.i32 t1, r49
    *FMA.f32.clamp_m1_1 r13:t0, r13, r15.neg, t0
    +FADD.f32 t1, t1, r15
    *FMA.f32 r5:t0, t1, r7.neg, r5
    +FRSQ.f32 t1, r12
    *FADD.f32 t0, r13, r14
    +FRCP.f32 t1, t1
    *FMA.f32 t0, t0, r7, r6
    +FADD.f32 r12:t1, t1, r7.neg
    *FMA.f32 t0, t0, t0, #0.neg
    +FMIN.f32 r7:t1, 0x40c90fdb /* 6.283185 */, r11
    *FMA.f32 t0, r5, r5, t0
    +FRSQ.f32 r6:t1, r9
    *NOP t0
    +FRSQ.f32 r5:t1, t0
}

clause_161:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +FRCP.f32 r6:t1, r6
    *NOP t0
    +FRCP.f32 t1, r5
    *NOP t0
    +FMIN.f32 r5:t1, r6, t1
    *FCMP.f32.ge.m1 t0, r10, r7
    +FADD.f32 t1, r12.abs, #0.x.neg
    *CSEL.i32.eq r5:t0, t0, #0, r5, t1
    +IADD.s32 r6:t1, r2, 0x00000050 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r6, t1, @r9
}

clause_167:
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
    +JUMP t1, clause_174
}

clause_172:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r9:t1, r5
    *NOP t0
    +MOV.i32 r5:t1, r8
}

clause_174:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r8:t0, r9
    +ICMP.i32.m1.eq t1, r4, 0x00000002 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_327
}

clause_177:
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

clause_181:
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
    +BRANCHZ.i16.eq t1, r12.h0, clause_191
}

clause_188:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +MOV.i32 r5:t1, #0.x
    *MOV.i32 r6:t0, #0
    +MOV.i32 r7:t1, #0.x
    *MOV.i32 r8:t0, #0
    +JUMP t1, clause_324
}

clause_191:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FADD.f32 r14:t1, r0, r5.neg
    *NOP t0
    +FRCP.f32 r15:t1, r6
}

clause_193:
ds(0) nbb load ncph next_load dwb(0) 
{
    *FMA.f32 r14:t0, r14, r15, #0.neg
    +S32_TO_F32 t1, r11
    *NOP t0
    +FMIN.f32 r15:t1, t0, t1
    *FCMP.f32.lt.m1 r14:t0, #0, r14
    +IADD.s32 r12:t1, r2, 0x00000090 /* 0.000000 */
    *NOP t0
    +F32_TO_S32.rtz t1, r15
    *CSEL.s32.gt t0, r11, t1, t1, r11
    +ICMP.u32.gt r13:t1, r2, r12
    *CSEL.i32.eq r14:t0, r14, #0, #0, t0
    +IADD.s32 t1, t, 0xffffffff /* -nan */
    *CSEL.s32.gt t0, t1, #0, t1, #0
    +IADD.s32 t1, r13, r3
    *CSEL.s32.gt r15:t0, r11, t0, t0, r11
    +LOAD.i64 t1, r12, t1, @r12
}

clause_199:
ds(0) nbb load ncph next_load dwb(0) 
{
    *RSHIFT_OR.i32 r48:t0, r15, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r15, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r48, 0x00000004 /* 0.000000 */
    +IADD.s32 r48:t1, r13, t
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

clause_206:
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

clause_213:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r15:t1, r48, r50.neg
    *NOP t0
    +MOV.i32 r0:t1, r0
    *FADD.f32 r48:t0, r49, r51.neg
    +FADD.f32 r49:t1, t1, r50.neg
    *FMA.f32 t0, t0, t0, #0.neg
    +MOV.i32 r1:t1, r1
    *FMA.f32 r52:t0, r15, r15, t0
    +FADD.f32 r50:t1, t1, r51.neg
    *FMA.f32 t0, t1, r48, #0.neg
    +NOP t1
    *FMA.f32 r51:t0, r49, r15, t0
    +NOP t1
    *NOP t0
    +FMAX.f32 r52:t1, r52, 0x358637bd /* 0.000001 */
}

clause_219:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FRCP.f32 t1, r52
    *FMA.f32.clamp_0_1 r51:t0, r51, t1, #0.neg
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
}

clause_225:
ds(0) nbb load ncph next_load dwb(0) 
{
    *RSHIFT_OR.i32 r49:t0, r48, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r48, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r49, 0x00000004 /* 0.000000 */
    +IADD.s32 r49:t1, r13, t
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

clause_232:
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

clause_239:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r50:t1, r0, r51.neg
    *NOP t0
    +FADD.f32 r49:t1, r49, r52.neg
}

clause_241:
ds(0) nbb ncph 
{
    *FMA.f32 t0, r49, r49, #0.neg
    +FADD.f32 r48:t1, r48, r51.neg
    *FMA.f32 t0, t1, t1, t0
    +FADD.f32 r51:t1, r1, r52.neg
    *FMA.f32 t0, t1, r49, #0.neg
    +FMAX.f32 t1, t0, 0x358637bd /* 0.000001 */
    *FMA.f32 t0, r50, r48, t0
    +FRCP.f32 t1, t1
    *FMA.f32.clamp_0_1 r52:t0, t0, t1, #0.neg
    +NOP t1
    *FMA.f32 r48:t0, r48, t0.neg, r50
    +NOP t1
    *FMA.f32 r49:t0, r49, r52.neg, r51
    +NOP t1
    *NOP t0
    +FRSQ.f32 r15:t1, r15
}

clause_247:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 t0, r49, r49, #0.neg
    +FRCP.f32 t1, r15
    *FMA.f32 t0, r48, r48, t0
    +FMIN.f32 r15:t1, 0x4e6e6b28 /* 1000000000.000000 */, t1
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
}

clause_253:
ds(0) nbb load ncph next_load dwb(0) 
{
    *RSHIFT_OR.i32 r49:t0, r11, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r11, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r49, 0x00000004 /* 0.000000 */
    +IADD.s32 r49:t1, r13, t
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

clause_260:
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

clause_267:
ds(0) nbb ncph 
{
    *NOP t0
    +MOV.i32 t1, r50
    *FADD.f32 r11:t0, r49, r51.neg
    +FADD.f32 r49:t1, t1, r52.neg
    *NOP t0
    +FADD.f32 r50:t1, r0, r51.neg
}

clause_270:
ds(0) nbb ncph next_load dwb(0) 
{
    *FMA.f32 t0, r49, r49, #0.neg
    +MOV.i32 r1:t1, r1
    *FMA.f32 t0, r11, r11, t0
    +FADD.f32 r51:t1, t1, r52.neg
    *FMA.f32 t0, t1, r49, #0.neg
    +FMAX.f32 t1, t0, 0x358637bd /* 0.000001 */
    *FMA.f32 t0, r50, r11, t0
    +FRCP.f32 t1, t1
    *FMA.f32.clamp_0_1 r52:t0, t0, t1, #0.neg
    +NOP t1
    *FMA.f32 r11:t0, r11, t0.neg, r50
    +NOP t1
    *FMA.f32 t0, r49, r52.neg, r51
    +NOP t1
    *FMA.f32 r49:t0, t0, t0, #0.neg
    +NOP t1
}

clause_276:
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

clause_282:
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
    +BRANCHZ.i16.eq t1, t1.h0, clause_290
}

clause_287:
ds(0) nbb r_uncond dwb(0) 
{
    *MOV.i32 r5:t0, r11
    +MOV.i32 r6:t1, r15
    *MOV.i32 r7:t0, r49
    +JUMP t1, clause_324
}

clause_290:
ds(0) nbb ncph next_load dwb(0) 
{
    *RSHIFT_OR.i32 r10:t0, r14, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 r50:t0, r14, #0, 0x0000001f /* 0.000000 */
    +NOP t1
}

clause_293:
ds(0) nbb load ncph next_load dwb(0) 
{
    *LSHIFT_OR.i32 r10:t0, r50, r10, 0x00000004 /* 0.000000 */
    +NOP t1
    *RSHIFT_OR.i32 r50:t0, r48, #0, 0x0000001c /* 0.000000 */
    +NOP t1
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

clause_300:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 t1, r7, 0xffffffff /* -nan */
    *NOP t0
    +S32_TO_F32 t1, t1
    *FMA.f32 r6:t0, r6, t1, r5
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

clause_306:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FMAX.f32 t1, r0, r50
    *NOP t0
    +FMIN.f32 r10:t1, t1, r12
    *FADD.f32 t0, r12, r50.neg
    +FMAX.f32 t1, t, 0x358637bd /* 0.000001 */
    *FADD.f32 t0, r10, r50.neg
    +FRCP.f32 t1, t1
    *FMA.f32 t0, t0, t1, #0.neg
    +FADD.f32 t1, r13, r51.neg
    *FMA.f32 r10:t0, t0, t1, r51
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r1, r9.neg
    *NOP t0
    +FADD.f32.clamp_0_1 r9:t1, 0x3f000000 /* 0.500000 */, t1.neg
}

clause_312:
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

clause_318:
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

clause_324:
ds(0) nbb r_uncond 
{
    *NOP t0
    +MOV.i32 r9:t1, r5
    *MOV.i32 r5:t0, r8
    +JUMP t1, clause_328
}

clause_327:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r9:t1, r8
}

clause_328:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r8:t0, r9
    +ICMP.i32.m1.eq t1, r4, 0x00000003 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_386
}

clause_331:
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

clause_335:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r9:t1, r2, 0x00000040 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 r10:t1, t1, r3
    *FADD.f32 r6:t0, r1, r6.neg
    +FRCP.f32 t1, r8
    *FMA.f32 r13:t0, t0, t1, #0.neg
    +LOAD.i128 t1, r9, r10, @r9
}

clause_339:
ds(0) nbb ncph 
{
    *FMA.f32 r13:t0, r13, r11, #0.neg
    +FRCP.f32 r15:t1, r11
    *FMA.f32 r48:t0, r8, t1, #0.neg
    +NOP t1
    *NOP t0
    +FRCP.f32 r51:t1, r10
    *FMA.f32 r52:t0, r7, t1, #0.neg
    +FADD.f32 r5:t1, r0, r5.neg
    *FADD.f32 t0, r13, 0x3f000000 /* 0.500000 */
    +FADD.f32 r11:t1, r11, 0xbf000000 /* -0.500000 */
    *FMA.f32 t0, r8, 0x3f000000 /* 0.500000 */.neg, r6
    +FROUND.f32.rtn r14:t1, t0
    *FMA.f32 t0, r8, 0x3f000000 /* 0.500000 */.neg, t0.abs
    +FADD.f32 r6:t1, t, r9
    *NOP t0
    +FADD.f32 r49:t1, r13, r14.neg
}

clause_345:
ds(0) nbb ncph 
{
    *FMA.f32.clamp_0_1 r48:t0, r49, r48, 0x3f000000 /* 0.500000 */
    +FRCP.f32 t1, r7
    *FMA.f32 t0, r5, t1, #0.neg
    +FADD.f32 t1, r14, 0xbf000000 /* -0.500000 */
    *FMA.f32 r49:t0, t0, r10, #0.neg
    +FADD.f32 r14:t1, t1, r48
    *FMA.f32 t0, r7, 0x3f000000 /* 0.500000 */.neg, r5
    +FADD.f32 r50:t1, t0, 0x3f000000 /* 0.500000 */
    *FMA.f32 t0, r7, 0x3f000000 /* 0.500000 */.neg, t0.abs
    +FADD.f32 r10:t1, r10, 0xbf000000 /* -0.500000 */
    *FROUND.f32.rtn r50:t0, r50
    +FADD.f32 r5:t1, t0, r9
    *FADD.f32.clamp_0_inf r7:t0, r6, #0.neg
    +FADD.f32 r53:t1, r49, t0.neg
    *NOP t0
    +FADD.f32 r48:t1, r50, 0xbf000000 /* -0.500000 */
}

clause_351:
ds(0) nbb ncph next_load dwb(0) 
{
    *FADD.f32.clamp_0_inf r8:t0, r5, #0.neg
    +FMAX.f32 t1, r14, 0x3f000000 /* 0.500000 */
    *FMA.f32.clamp_0_1 t0, r53, r52, 0x3f000000 /* 0.500000 */
    +FMIN.f32 r11:t1, t1, r11
    *FADD.f32 t0, r48, t0
    +FMAX.f32 t1, t, 0x3f000000 /* 0.500000 */
    *FCMP.f32.lt.m1 r48:t0, r12, 0x3fc00000 /* 1.500000 */
    +FMIN.f32 r10:t1, t1, r10
    *FROUND.f32.rtn t0, r13
    +FADD.f32 t1, t, 0x3f000000 /* 0.500000 */
    *FCMP.f32.lt.m1 r12:t0, r12, 0x3f000000 /* 0.500000 */
    +MUX.i32 t1, r11, t1, r48
    *FROUND.f32.rtn r14:t0, r49
    +MUX.i32 r11:t1, t1, r13, t0
    *NOP t0
    +FMAX.f32 r5:t1, r5, r6
}

clause_357:
ds(0) nbb load ncph next_load dwb(0) 
{
    *FMA.f32 t0, r7, r7, #0.neg
    +FMIN.f32 r5:t1, r5, #0.x
    *FMA.f32 t0, r8, r8, t0
    +FADD.f32 t1, r14, 0x3f000000 /* 0.500000 */
    *CSEL.i32.eq t0, r48, #0, r10, t1
    +FRSQ.f32 t1, t0
    *CSEL.i32.eq r10:t0, r12, #0, t0, r49
    +FRCP.f32 r6:t1, t1
    *NOP t0
    +IADD.s32 r12:t1, r2, 0x00000080 /* 0.000000 */
    *FADD.f32 r5:t0, r6, r5
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *FMA.f32 r11:t0, r11, r15, #0.neg
    +LOAD.i128 t1, r12, t1, @r12
}

clause_363:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *NOP t0
    +FADD.f32 t1, r15, r13.neg
    *FMA.f32 r11:t0, r11, t1, r13
    +MOV.i32 t1, r14
    *FMA.f32 t0, r10, r51, #0.neg
    +FADD.f32 t1, t1, r12.neg
    *FMA.f32 r10:t0, t0, t1, r12
    +IADD.s32 r6:t1, r2, 0x00000098 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *FADD.f32 t0, r5, r9.neg
    +IADD.s32 t1, t1, r3
    *FADD.f32.clamp_0_1 t0, 0x3f000000 /* 0.500000 */, t0.neg
    +LOAD.i32 t1, r6, t1, @r6
    *FCMP.f32.lt.m1 t0, #0, r9
    +MUX.i32 r5:t1, 0x3f800000 /* 1.000000 */, t0, t
}

clause_370:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +WMASK.subgroup8 r7:t1, 0xffffffff /* -nan */, fill:0
    *NOP t0
    +ISUB.s32 t1, #0.x, t1
    *LSHIFT_AND.i32 t0, r7, t1, #0
    +NOP t1
    *CLZ.u32 t0, t0
    +ISUB.s32 t1, 0x0000001f /* 0.000000 */, t
    *NOP t0
    +SWZ.v4i8 t1, t1.b0000
    *NOP t0
    +CLPER.i32.subgroup8.zero r7:t1, r6, t1
    *NOP t0
    +ICMP.i32.m1.eq t1, t1, r6
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_380
}

clause_377:
ds(0) nbb r_uncond tex dwb(0) 
{
    *NOP t0
    +MOV.i32 r6:t1, r7
    *NOP t0
    +TEXC.skip t1, r10, r11, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r6
    *NOP t0
    +JUMP t1, clause_382
}

clause_380:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_370
}

clause_382:
ds(0) nbb r_uncond 
{
    *FMA.f32 r10:t0, r6, r5, #0.neg
    +NOP t1
    *FMA.f32 r6:t0, r7, r5, #0.neg
    +NOP t1
    *FMA.f32 r7:t0, r8, r5, #0.neg
    +NOP t1
    *FMA.f32 r5:t0, r9, r5, #0.neg
    +JUMP t1, clause_387
}

clause_386:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r10:t1, r8
}

clause_387:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r4, 0x00000004 /* 0.000000 */
    *MOV.i32 r8:t0, r10
    +BRANCHZ.i16.eq t1, t1.h0, clause_544
}

clause_390:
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

clause_394:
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

clause_399:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +ICMP.s32.m1.gt t1, r5, r6
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_404
}

clause_402:
ds(0) nbb next_load dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_406
}

clause_404:
ds(0) nbb r_uncond next_load dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_483
}

clause_406:
ds(0) nbb load ncph dwb(0) 
{
    *LSHIFT_OR.i32 r13:t0, r6, #0, 0x00000001 /* 0.000000 */
    +NOP t1
    *RSHIFT_OR.i32 r14:t0, t0, #0, 0x0000001c /* 0.000000 */
    +NOP t1
    *ARSHIFT.i32 t0, r13, #0, 0x0000001f /* 0.000000 */
    +NOP t1
    *LSHIFT_OR.i32 t0, t0, r14, 0x00000004 /* 0.000000 */
    +IADD.s32 r14:t1, r8, t
    *LSHIFT_OR.i32 r15:t0, r6, #0, 0x00000005 /* 0.000000 */
    +IADD.s32 r48:t1, r7, t
    *NOP t0
    +ICMP.u32.gt t1, r7, t1
    *NOP t0
    +IADD.s32 t1, t1, r14
    *NOP t0
    +LOAD.i128 t1, r48, t1, @r48
}

clause_413:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +FADD.f32 r14:t1, r48, r0.neg
    *NOP t0
    +IADD.s32 r13:t1, r13, 0x00000001 /* 0.000000 */
}

clause_416:
ds(0) nbb load ncph dwb(0) 
{
    *FADD.f32 r48:t0, r49, r1.neg
    +MOV.i32 t1, r51
    *FADD.f32 r49:t0, r50, r0.neg
    +FADD.f32 r50:t1, t1, r1.neg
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

clause_423:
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

clause_428:
ds(0) nbb ncph 
{
    *CSEL.i32.eq t0, r52, #0, #0, 0x00000008 /* 0.000000 */
    +IADD.s32 r51:t1, r51, t
    *FMA.f32 t0, 0xc0000000 /* -2.000000 */, r50, r48
    +MOV.i32 r48:t1, r48
    *FADD.f32 r15:t0, t0, r15
    +FADD.f32 r50:t1, t1, r50.neg
    *FMA.f32 t0, r48, 0x3f000000 /* 0.500000 */, #0.neg
    +FRCP.f32 t1, t1
    *FMA.f32 t0, t0, t1, #0.neg
    +NOP t1
    *FCMP.f32.eq.m1 t0, r50, #0
    +MUX.i32 r52:t1, t0, #0.x, t
    *FMA.f32 t0, r15, r48, #0.neg
    +NOP t1
    *FMA.f32.clamp_0_inf r53:t0, r50, r50, t0.neg
    +NOP t1
}

clause_435:
ds(0) nbb ncph 
{
    *RSHIFT_OR.i32 r51:t0, 0x00002e74 /* 0.000000 */, #0, r51
    +FRSQ.f32 t1, r53
    *LSHIFT_AND.i32 r58:t0, 0x00000001 /* 0.000000 */, t0, #0
    +FRCP.f32 r53:t1, t1
    *FADD.f32 t0, r50, t1.neg
    +FRCP.f32 r55:t1, r15
    *FMA.f32 r54:t0, t0, t1, #0.neg
    +FADD.f32 t1, r50, r53
    *FMA.f32 t0, t1, r55, #0.neg
    +FCMP.f32.lt.m1 t1, r15.abs, 0x37800000 /* 0.000015 */
    *CSEL.i32.eq r54:t0, t1, #0, r54, r52
    +MUX.i32 r52:t1, t0, r52, t1
    *FMA.f32 r53:t0, 0xc0000000 /* -2.000000 */, r49, r14
    +NOP t1
    *NOP t0
    +FADD.f32 r55:t1, r14, r49.neg
}

clause_442:
ds(0) nbb ncph 
{
    *FADD.f32 r53:t0, r53, r13
    +FADD.f32 r56:t1, r55, r55
    *FMA.f32 t0, t0, r54, t1.neg
    +NOP t1
    *FMA.f32 r54:t0, t0, r54, r14
    +NOP t1
    *FMA.f32.clamp_0_1 r57:t0, t0.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +NOP t1
    *LSHIFT_AND.i32 r51:t0, r51, 0x00000003 /* 0.000000 */, #0
    +ICMP.i32.m1.ne r58:t1, r58, 0x00000000 /* 0.000000 */
    *NOP t0
    +MOV.i32 t1, r49
    *FMA.f32 r56:t0, r53, r52, r56.neg
    +FCMP.f32.lt.m1 t1, #0.x, t1
    *NOP t0
    +MUX.i32 r49:t1, 0x00000000 /* 0.000000 */, 0x00000004 /* 0.000000 */, t1
}

clause_449:
ds(0) nbb ncph 
{
    *NOP t0
    +FCMP.f32.lt.m1 t1, #0.x, r13
    *FMA.f32 r52:t0, r56, r52, r14
    +MUX.i32 r13:t1, 0x00000000 /* 0.000000 */, 0x00000008 /* 0.000000 */, t1
    *NOP t0
    +FADD.f32.clamp_0_1 r56:t1, t0, 0x3f000000 /* 0.500000 */
    *FADD.f32.clamp_0_1 t0, r54, 0x3f000000 /* 0.500000 */
    +FMAX.f32 t1, r12, r57
    *CSEL.i32.eq r54:t0, r58, #0, #0, t0
    +MUX.i32 r57:t1, r12, t1, r58
    *FADD.f32 t0, t0, r56.neg
    +ICMP.u32.m1.gt r58:t1, r51, 0x00000001 /* 0.000000 */
    *CSEL.i32.eq r54:t0, t1, #0, r54, t0
    +FCMP.f32.lt.m1 t1, #0.x, r14
    *CSEL.i32.eq t0, t1, #0, #0, 0x00000002 /* 0.000000 */
    +IADD.s32 r49:t1, t, r49
}

clause_456:
ds(0) nbb ncph 
{
    *FMA.f32.clamp_0_1 r52:t0, r52.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +IADD.s32 r13:t1, r49, r13
    *FMA.f32 t0, r14, 0x3f000000 /* 0.500000 */, #0.neg
    +FRCP.f32 t1, r55
    *FMA.f32 r49:t0, t0, t1, #0.neg
    +NOP t1
    *FMA.f32 t0, r53, r14, #0.neg
    +NOP t1
    *FMA.f32.clamp_0_inf t0, r55, r55, t0.neg
    +IADD.s32 r6:t1, r6, 0x00000001 /* 0.000000 */
    *FCMP.f32.eq.m1 t0, r55, #0
    +FRSQ.f32 t1, t0
    *CSEL.i32.eq r49:t0, t0, #0, r49, #0
    +FRCP.f32 r14:t1, t1
    *NOP t0
    +FADD.f32 r56:t1, r55, t1.neg
}

clause_463:
ds(0) nbb ncph 
{
    *FADD.f32 t0, r55, r14
    +FRCP.f32 r55:t1, r53
    *FMA.f32 t0, t0, t1, #0.neg
    +FCMP.f32.lt.m1 r53:t1, r53.abs, 0x37800000 /* 0.000015 */
    *NOP t0
    +MUX.i32 r14:t1, t0, r49, t1
    *FMA.f32 t0, r56, r55, #0.neg
    +MOV.i32 t1, r50
    *CSEL.i32.eq r55:t0, r53, #0, t0, r49
    +FADD.f32 r49:t1, t1, t1
    *FMA.f32 t0, r15, t0, t1.neg
    +MOV.i32 t1, r51
    *FMA.f32 r50:t0, t0, r55, r48
    +ICMP.i32.m1.eq r51:t1, t1, #0.x
    *NOP t0
    +MUX.i32 r54:t1, r54, #0.x, t1
}

clause_469:
ds(0) nbb ncph 
{
    *NOP t0
    +FMAX.f32 t1, r57, r52
    *FMA.f32.clamp_0_1 r53:t0, r50.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +MUX.i32 t1, r57, t1, r58
    *RSHIFT_OR.i32 r13:t0, 0x00002e74 /* 0.000000 */, #0, r13
    +MUX.i32 r12:t1, t1, r12, r51
    *LSHIFT_AND.i32 r55:t0, 0x00000001 /* 0.000000 */, t0, #0
    +FADD.f32 r11:t1, r11, r54
    *NOP t0
    +MOV.i32 t1, r50
    *FMA.f32 t0, r15, r14, r49.neg
    +FADD.f32.clamp_0_1 r50:t1, t1, 0x3f000000 /* 0.500000 */
    *FMA.f32 r14:t0, t0, r14, r48
    +FADD.f32.clamp_0_1 r15:t1, t, 0x3f000000 /* 0.500000 */
    *NOP t0
    +ICMP.i32.m1.ne r55:t1, r55, #0.x
}

clause_476:
ds(0) nbb r_uncond 
{
    *CSEL.i32.eq r50:t0, r55, #0, #0, r50
    +FADD.f32 r15:t1, t, r15.neg
    *LSHIFT_AND.i32 r13:t0, r13, 0x00000003 /* 0.000000 */, #0
    +ICMP.u32.m1.gt r48:t1, t, 0x00000001 /* 0.000000 */
    *NOP t0
    +MUX.i32 r15:t1, r50, r15, t1
    *FMA.f32.clamp_0_1 t0, r14.abs, 0x40000000 /* 2.000000 */.neg, 0x3f800000 /* 1.000000 */
    +FMAX.f32 t1, r10, r53
    *CSEL.i32.eq t0, r55, #0, r10, t1
    +FMAX.f32 t1, t, t0
    *CSEL.i32.eq t0, r48, #0, t0, t1
    +ICMP.i32.m1.eq t1, r13, #0.x
    *CSEL.i32.eq t0, t1, #0, r15, #0
    +MUX.i32 r10:t1, t0, r10, t1
    *FADD.f32 r9:t0, r9, t0.neg
    +JUMP t1, clause_399
}

clause_483:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +FADD.f32 t1, r12, r10
    *FMA.f32 t0, r9, r10, #0.neg
    +FMAX.f32 t1, t1, 0x37800000 /* 0.000015 */
    *FMA.f32 t0, r11, r12, t0
    +FRCP.f32 t1, t1
    *FMA.f32 r5:t0, t0.abs, t1, #0.neg
    +IADD.s32 r6:t1, r2, 0x0000002c /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r6, t1, @r6
}

clause_489:
ds(0) nbb r_uncond ncph next_load dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq t1, r6, #0.x
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_499
}

clause_492:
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

clause_496:
ds(0) nbb r_uncond 
{
    *NOP t0
    +MOV.i32 r6:t1, r12
    *MOV.i32 r7:t0, r13
    +MOV.i32 r8:t1, r14
    *MOV.i32 r10:t0, r15
    +JUMP t1, clause_539
}

clause_499:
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

clause_503:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r7:t1, r14, r12.neg
    *NOP t0
    +FADD.f32 r10:t1, r0, r12.neg
}

clause_505:
ds(0) nbb ncph next_load dwb(0) 
{
    *FADD.f32 r8:t0, r15, r13.neg
    +FADD.f32 r12:t1, r1, r13.neg
    *FMA.f32 t0, t1, t0, #0.neg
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
}

clause_511:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +FMAX.f32 r10:t1, r14, 0x358637bd /* 0.000001 */
    *NOP t0
    +FRCP.f32 r8:t1, r8
    *FMA.f32 r7:t0, r13, r7, #0.neg
    +FRCP.f32 t1, r10
    *FMA.f32 t0, r8, t1, #0.neg
    +ICMP.i32.m1.eq t1, r6, 0x00000001 /* 0.000000 */
    *CSEL.i32.eq r6:t0, t1, #0, t0, r7
    +IADD.s32 r7:t1, r2, 0x00000080 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r7, t1, @r12
}

clause_518:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *FADD.f32.clamp_0_1 r6:t0, r6, #0.neg
    +FADD.f32 t1, r14, r12.neg
    *FMA.f32 r7:t0, t0, t1, r12
    +NOP t1
    *NOP t0
    +FADD.f32 t1, r15, r13.neg
    *FMA.f32 r6:t0, r6, t1, r13
    +IADD.s32 r8:t1, r2, 0x00000098 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r8, t1, @r8
}

clause_524:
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
    +BRANCHZ.i16.eq t1, t1.h0, clause_534
}

clause_531:
ds(0) nbb r_uncond tex dwb(0) 
{
    *NOP t0
    +MOV.i32 r12:t1, r10
    *NOP t0
    +TEXC.skip t1, r7, r6, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r12
    *NOP t0
    +JUMP t1, clause_536
}

clause_534:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_524
}

clause_536:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r6:t1, r12
    *MOV.i32 r7:t0, r13
    +MOV.i32 r8:t1, r14
    *NOP t0
    +MOV.i32 r10:t1, r15
}

clause_539:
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
    +JUMP t1, clause_545
}

clause_544:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r9:t1, r8
}

clause_545:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r8:t0, r9
    +ICMP.i32.m1.eq t1, r4, 0x00000005 /* 0.000000 */
    *NOP t0
    +BRANCHZ.i16.eq t1, t1.h0, clause_576
}

clause_548:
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

clause_552:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +FADD.f32 t1, r0, r5.neg
    *NOP t0
    +FADD.f32 r5:t1, t1.abs, r7.neg
    *FADD.f32 t0, r1, r6.neg
    +IADD.s32 r7:t1, r2, 0x00000040 /* 0.000000 */
    *FADD.f32 r6:t0, t0.abs, r8.neg
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i64 t1, r7, t1, @r7
}

clause_557:
ds(0) nbb ncph 
{
    *NOP t0
    +FADD.f32 r6:t1, r6, r7
    *NOP t0
    +FADD.f32 r5:t1, r5, r7
}

clause_559:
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
    *NOP t0
    +FADD.f32 t1, t1, r5
    *FADD.f32 r5:t0, t1, r7.neg
    +FMAX.f32 t1, r8, 0x358637bd /* 0.000001 */
    *NOP t0
    +FRCP.f32 r6:t1, t1
}

clause_565:
ds(0) nbb load ncph dwb(0) 
{
    *FMA.f32.clamp_0_1 r6:t0, r5, r6.neg, 0x3f000000 /* 0.500000 */
    +NOP t1
    *FMA.f32 r7:t0, 0xc0000000 /* -2.000000 */, t0, 0x40400000 /* 3.000000 */
    +NOP t1
    *FMA.f32 t0, r6, r6, #0.neg
    +FADD.f32.clamp_0_1 r5:t1, 0x3f000000 /* 0.500000 */, r5.neg
    *FMA.f32 t0, t0, r7, #0.neg
    +FCMP.f32.lt.m1 t1, #0.x, r8
    *CSEL.i32.eq r5:t0, t1, #0, r5, t0
    +IADD.s32 r6:t1, r2, 0x00000050 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i128 t1, r6, t1, @r6
}

clause_572:
ds(0) nbb r_uncond 
{
    *FMA.f32 r9:t0, r9, r5, #0.neg
    +NOP t1
    *FMA.f32 r8:t0, r8, r5, #0.neg
    +NOP t1
    *FMA.f32 r10:t0, r7, r5, #0.neg
    +NOP t1
    *FMA.f32 r11:t0, r6, r5, #0.neg
    +JUMP t1, clause_579
}

clause_576:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +MOV.i32 r11:t1, r8
    *MOV.i32 r10:t0, r6
    +MOV.i32 r9:t1, r5
    *NOP t0
    +MOV.i32 r8:t1, r7
}

clause_579:
ds(0) nbb r_uncond ncph dwb(0) 
{
    *MOV.i32 r5:t0, r11
    +MOV.i32 r6:t1, r10
    *MOV.i32 r7:t0, r8
    +ICMP.i32.m1.eq t1, r4, 0x00000006 /* 0.000000 */
    *MOV.i32 r8:t0, r9
    +BRANCHZ.i16.eq t1, t1.h0, clause_616
}

clause_582:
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

clause_586:
ds(0) nbb load ncph next_load dwb(0) 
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

clause_590:
ds(0) nbb r_uncond load ncph dwb(0) 
{
    *NOP t0
    +FADD.f32 t1, r10, r8.neg
    *FMA.f32 r1:t0, r1, t1, r8
    +NOP t1
    *FADD.f32 t0, r0, r4.neg
    +FRCP.f32 t1, r6
    *FMA.f32 t0, t0, t1, #0.neg
    +FADD.f32 t1, r9, r7.neg
    *FMA.f32 r0:t0, t0, t1, r7
    +IADD.s32 r4:t1, r2, 0x00000098 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r3
    *NOP t0
    +LOAD.i32 t1, r4, t1, @r4
}

clause_596:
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
    +BRANCHZ.i16.eq t1, t1.h0, clause_606
}

clause_603:
ds(0) nbb r_uncond tex td next_load dwb(0) 
{
    *NOP t0
    +MOV.i32 r4:t1, r5
    *NOP t0
    +TEXC.skip t1, r0, r1, 0xf468700d /* -73662446961779887838314572546048.000000 */, @r4
    *NOP t0
    +JUMP t1, clause_608
}

clause_606:
ds(0) nbb r_uncond dwb(0) 
{
    *NOP t0
    +JUMP t1, clause_596
}

clause_608:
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

clause_612:
ds(0) nbb r_uncond td next_atest dwb(6) 
{
    *FMA.f32 r1:t0, r4, r0, #0.neg
    +NOP t1
    *FMA.f32 r2:t0, r5, r0, #0.neg
    +NOP t1
    *FMA.f32 r3:t0, r6, r0, #0.neg
    +NOP t1
    *FMA.f32 r4:t0, r7, r0, #0.neg
    +JUMP t1, clause_619
}

clause_616:
ds(0) nbb r_uncond td ncph next_atest dwb(6) 
{
    *NOP t0
    +MOV.i32 r1:t1, r5
    *MOV.i32 r2:t0, r6
    +MOV.i32 r3:t1, r7
    *NOP t0
    +MOV.i32 r4:t1, r8
}

clause_619:
ds(0) nbb atest td ncph next_blend dwb(0, 6, 7) 
{
    *NOP t0
    +ATEST r60:t1, r60, r4, @r60
}

clause_620:
ds(0) eos blend td 
{
    *MOV.i32 r0:t0, r1
    +MOV.i32 r1:t1, r2
    *MOV.i32 r2:t0, r3
    +MOV.i32 r3:t1, r4
    *NOP t0
    +BLEND r48:t1, r60, blend_descriptor_0.x, blend_descriptor_0.y, @r0
}


