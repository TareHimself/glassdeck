== vertex: position ==
clause_0:
ds(0) nbb ncph 
{
    *NOP t0
    +U16_TO_U32 r0:t1, r61
    *IMUL.i32 t0, t1, 0x0000aaab /* 0.000000 */
    +U16_TO_U32 r2:t1, r61.h1
    *IMUL.i32 t0, t1, 0x0000aaab /* 0.000000 */
    +U16_TO_U32 t1, t0.h1
    *IMUL.i32 t0, r0, 0x0000aaaa /* 0.000000 */
    +IADD.s32 r1:t1, t0, t1
    *U16_TO_U32 t0, t1
    +IADD.s32 r0:t1, t0, t
}

clause_4:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +U16_TO_U32 t1, r0.h1
    *U16_TO_U32 t0, r1.h1
    +IADD.s32 t1, t1, t
    *IMUL.i32 t0, r2, 0x0000aaaa /* 0.000000 */
    +IADD.s32 t1, t, t1
    *RSHIFT_OR.i32 r0:t0, t1, #0, 0x00000002 /* 0.000000 */
    +U16_TO_U32 t1, t
    *IMUL.i32 t0, t1, 0x00000028 /* 0.000000 */
    +NOP t1
    *U16_TO_U32 t0, t0.h1
    +U16_TO_U32 t1, r0.h1
    *IMUL.i32 t0, t1, 0x00000028 /* 0.000000 */
    +IADD.s32 t1, t, t0
    *NOP t0
    +U16_TO_U32 r1:t1, t1.h1
}

clause_11:
ds(0) nbb load ncph next_load dwb(0) 
{
    *ARSHIFT.i32 t0, r0, #0, 0x0000001f /* 0.000000 */
    +IADD.s32 t1, 0x00000000 /* 0.000000 */, r1
    *IMUL.i32 t0, t0, 0x00000028 /* 0.000000 */
    +IADD.s32 r1:t1, t1, t
    *IMUL.i32 t0, r0, 0x00000028 /* 0.000000 */
    +NOP t1
    *NOP t0
    +IADD.s32 r2:t1, u0.w0, t0
    *NOP t0
    +IADD.s32 r1:t1, u0.w1, r1
    *NOP t0
    +ICMP.u32.gt t1, u0.w0, r2
    *NOP t0
    +IADD.s32 r1:t1, t1, r1
    *NOP t0
    +LOAD.i32 t1, r2, t1, @r3
}

clause_18:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r4:t1, 0x00000004 /* 0.000000 */, r2
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r1
    *NOP t0
    +LOAD.i32 t1, r4, t1, @r4
}

clause_22:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r5:t1, 0x00000008 /* 0.000000 */, r2
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r1
    *NOP t0
    +LOAD.i32 t1, r5, t1, @r5
}

clause_26:
ds(0) nbb load ncph dwb(0) 
{
    *NOP t0
    +IADD.s32 r6:t1, 0x0000000c /* 0.000000 */, r2
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 r1:t1, t1, r1
    *IMUL.i32 t0, r0, 0x00000006 /* 0.000000 */
    +ISUB.s32 r0:t1, r61, t
    *NOP t0
    +ICMP.i32.m1.eq r2:t1, t1, 0x00000001 /* 0.000000 */
    *NOP t0
    +LOAD.i32 t1, r6, r1, @r1
}

clause_32:
ds(0) nbb ncph next_store dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq r6:t1, r0, 0x00000002 /* 0.000000 */
    *CSEL.i32.eq t0, r2, #0, t1, r2
    +ICMP.i32.m1.eq r7:t1, r0, 0x00000004 /* 0.000000 */
    *CSEL.i32.eq r2:t0, t0, #0, t1, t0
    +ICMP.i32.m1.eq t1, r0, 0x00000005 /* 0.000000 */
    *CSEL.i32.eq t0, r6, #0, r7, r6
    +MUX.i32 r0:t1, t1, t, t
    *NOP t0
    +MUX.i32 r2:t1, r3, r5, r2
    *CSEL.i32.eq r0:t0, r0, #0, r4, r1
    +MOV.i32 r1:t1, 0xbf800000 /* -1.000000 */
    *FMA.f32 r2:t0, r2, u1.w0, t1
    +NOP t1
    *FMA.f32 r0:t0, r0, u1.w1, r1
    +NOP t1
}

clause_39:
ds(0) eos store 
{
    *NOP t0
    +MOV.i32 t1, u4.w1
    *FMA.f32 r1:t0, r2, u3.w0, t1
    +NOP t1
    *NOP t0
    +MOV.i32 t1, u5.w0
    *FMA.f32 r0:t0, r0, u3.w1, t1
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
}

clause_1:
ds(0) nbb ncph 
{
    *IMUL.i32 t0, r0, 0x0000aaab /* 0.000000 */
    +NOP t1
    *U16_TO_U32 t0, t0.h1
    +U16_TO_U32 r2:t1, r61.h1
    *IMUL.i32 t0, t1, 0x0000aaab /* 0.000000 */
    +IADD.s32 r1:t1, t, t0
    *NOP t0
    +U16_TO_U32 t1, t1
    *IMUL.i32 t0, r0, 0x0000aaaa /* 0.000000 */
    +IADD.s32 t1, t, t1
    *NOP t0
    +U16_TO_U32 t1, t1.h1
    *U16_TO_U32 t0, r1.h1
    +IADD.s32 t1, t1, t
    *IMUL.i32 t0, r2, 0x0000aaaa /* 0.000000 */
    +IADD.s32 r0:t1, t, t1
}

clause_7:
ds(0) nbb ncph next_load dwb(0) 
{
    *RSHIFT_OR.i32 r0:t0, r0, #0, 0x00000002 /* 0.000000 */
    +U16_TO_U32 t1, t
    *IMUL.i32 t0, t1, 0x00000028 /* 0.000000 */
    +NOP t1
    *U16_TO_U32 t0, t0.h1
    +U16_TO_U32 t1, r0.h1
    *IMUL.i32 t0, t1, 0x00000028 /* 0.000000 */
    +IADD.s32 t1, t, t0
    *NOP t0
    +U16_TO_U32 t1, t1.h1
    *ARSHIFT.i32 t0, r0, #0, 0x0000001f /* 0.000000 */
    +IADD.s32 t1, 0x00000000 /* 0.000000 */, t1
    *IMUL.i32 t0, t0, 0x00000028 /* 0.000000 */
    +IADD.s32 r1:t1, t1, t
    *IMUL.i32 r2:t0, r0, 0x00000028 /* 0.000000 */
    +NOP t1
}

clause_14:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r2:t1, u0.w0, r2
    *NOP t0
    +IADD.s32 r1:t1, u0.w1, r1
    *NOP t0
    +ICMP.u32.gt t1, u0.w0, r2
    *NOP t0
    +IADD.s32 r1:t1, t1, r1
    *NOP t0
    +IADD.s32 r3:t1, r2, 0x00000010 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 r4:t1, t1, r1
    *NOP t0
    +LOAD.i32 t1, r3, t1, @r5
}

clause_20:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r6:t1, 0x00000014 /* 0.000000 */, r2
    *NOP t0
    +ICMP.u32.gt t1, r3, t1
    *NOP t0
    +IADD.s32 t1, t1, r4
    *NOP t0
    +LOAD.i32 t1, r6, t1, @r6
}

clause_24:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r7:t1, 0x00000018 /* 0.000000 */, r2
    *NOP t0
    +ICMP.u32.gt t1, r3, t1
    *NOP t0
    +IADD.s32 t1, t1, r4
    *NOP t0
    +LOAD.i32 t1, r7, t1, @r7
}

clause_28:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r8:t1, 0x0000001c /* 0.000000 */, r2
    *NOP t0
    +ICMP.u32.gt t1, r3, t1
    *NOP t0
    +IADD.s32 t1, t1, r4
    *NOP t0
    +LOAD.i32 t1, r8, t1, @r3
}

clause_32:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r4:t1, r2, 0x00000020 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r1
    *NOP t0
    +LOAD.i32 t1, r4, t1, @r4
}

clause_36:
ds(0) nbb load ncph next_attr dwb(0) 
{
    *NOP t0
    +IADD.s32 r8:t1, r2, 0x00000024 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 r1:t1, t1, r1
    *IMUL.i32 t0, r0, 0x00000006 /* 0.000000 */
    +ISUB.s32 r0:t1, r61, t
    *NOP t0
    +LOAD.i32 t1, r8, r1, @r1
}

clause_40:
ds(0) nbb attr ncph next_store dwb(0) 
{
    *NOP t0
    +ICMP.i32.m1.eq r2:t1, r0, 0x00000001 /* 0.000000 */
    *NOP t0
    +ICMP.i32.m1.eq r8:t1, r0, 0x00000002 /* 0.000000 */
    *CSEL.i32.eq t0, r2, #0, t1, r2
    +ICMP.i32.m1.eq r9:t1, r0, 0x00000004 /* 0.000000 */
    *CSEL.i32.eq r2:t0, t0, #0, t1, t0
    +ICMP.i32.m1.eq t1, r0, 0x00000005 /* 0.000000 */
    *CSEL.i32.eq t0, r8, #0, r9, r8
    +MUX.i32 r0:t1, t1, t, t
    *NOP t0
    +MUX.i32 r2:t1, r5, r7, r2
    *NOP t0
    +MUX.i32 r0:t1, r6, r3, r0
    *NOP t0
    +LEA_ATTR_IMM.f32 t1, r61, r62, attribute_index:1, @r5
}

clause_47:
ds(0) nbb store ncph next_attr 
{
    *NOP t0
    +MOV.i32 r3:t1, r0
    *NOP t0
    +ST_CVT.v2 t1, r5, r6, r7, @r2
}

clause_49:
ds(0) nbb attr ncph next_store dwb(0) 
{
    *NOP t0
    +LEA_ATTR_IMM.u32 t1, r61, r62, attribute_index:2, @r5
}

clause_50:
ds(0) osrb nbb store ncph next_attr 
{
    *NOP t0
    +ST_CVT t1, r5, r6, r7, @r4
}

clause_51:
ds(0) nbb attr ncph next_store dwb(0) 
{
    *NOP t0
    +LEA_ATTR_IMM.u32 t1, r61, r62, attribute_index:3, @r2
}

clause_52:
ds(0) eos store 
{
    *NOP t0
    +ST_CVT t1, r2, r3, r4, @r1
}


== fragment ==
clause_0:
ds(0) nbb vary ncph next_vary dwb(0) 
{
    *NOP t0
    +LD_VAR_FLAT_IMM.u32 t1, index:2, @r2
}

clause_1:
ds(0) nbb r_uncond vary ncph 
{
    *NOP t0
    +LD_VAR_FLAT_IMM.u32 t1, index:1, @r3
}

clause_2:
ds(0) nbb ncph dwb(0) 
{
    *NOP t0
    +WMASK.subgroup8 r4:t1, 0xffffffff /* -nan */, fill:0
    *NOP t0
    +ISUB.s32 r5:t1, #0.x, t1
}

clause_5:
ds(0) nbb r_uncond ncph 
{
    *LSHIFT_AND.i32 t0, r4, r5, #0
    +NOP t1
    *CLZ.u32 t0, t0
    +ISUB.s32 t1, 0x0000001f /* 0.000000 */, t
    *NOP t0
    +SWZ.v4i8 r4:t1, t1.b0000
    *NOP t0
    +CLPER.i32.subgroup8.zero r5:t1, r3, t1
    *NOP t0
    +CLPER.i32.subgroup8.zero r4:t1, r2, r4
    *NOP t0
    +ICMP.i32.m1.eq r6:t1, r5, r3
    *NOP t0
    +ICMP.i32.m1.eq t1, r4, r2
    *CSEL.i32.eq t0, r6, #0, #0, t1
    +BRANCHZ.i16.eq t1, t.h0, clause_15
}

clause_12:
ds(0) nbb r_uncond tex next_tex 
{
    *MOV.i32 r2:t0, r4
    +MOV.i32 r3:t1, r5
    *NOP t0
    +TEXC.skip t1, r0, r1, 0xf478700f /* -78733059034099362361334783016960.000000 */, @r2
    *NOP t0
    +JUMP t1, clause_17
}

clause_15:
ds(0) nbb r_uncond 
{
    *NOP t0
    +JUMP t1, clause_2
}

clause_17:
ds(0) nbb tex td ncph next_atest dwb(0, 6) 
{
    *NOP t0
    +MOV.i32 r6:t1, u2.w1
    *NOP t0
    +TEXC.skip t1, r0, r1, 0x1468700d /* 0.000000 */, @r6
}

clause_20:
ds(0) nbb atest td ncph next_blend dwb(0, 6, 7) 
{
    *FMA.f32 r1:t0, r3, r6, #0.neg
    +NOP t1
    *FMA.f32 t0, r5, r6, #0.neg
    +NOP t1
    *FMA.f32 r3:t0, t0, u2.w0, #0.neg
    +NOP t1
    *NOP t0
    +ATEST r60:t1, r60, t0, @r60
}

clause_23:
ds(0) eos blend td 
{
    *FMA.f32 r0:t0, r2, r6, #0.neg
    +NOP t1
    *FMA.f32 r2:t0, r4, r6, #0.neg
    +NOP t1
    *FMA.f32 r0:t0, r0, u2.w0, #0.neg
    +NOP t1
    *FMA.f32 r1:t0, r1, u2.w0, #0.neg
    +NOP t1
    *FMA.f32 r2:t0, r2, u2.w0, #0.neg
    +NOP t1
    *NOP t0
    +BLEND r48:t1, r60, blend_descriptor_0.x, blend_descriptor_0.y, @r0
}


