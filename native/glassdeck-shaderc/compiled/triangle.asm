== vertex: position ==
clause_0:
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +U16_TO_U32 t1, r61
    *IMUL.i32 t0, t1, 0x00000018 /* 0.000000 */
    +NOP t1
    *U16_TO_U32 t0, t0.h1
    +U16_TO_U32 t1, r61.h1
    *IMUL.i32 t0, t1, 0x00000018 /* 0.000000 */
    +IADD.s32 t1, t, t0
    *NOP t0
    +U16_TO_U32 r0:t1, t1.h1
}

clause_4:
ds(0) nbb load ncph next_load dwb(0) 
{
    *ARSHIFT.i32 t0, r61, #0, 0x0000001f /* 0.000000 */
    +IADD.s32 t1, 0x00000000 /* 0.000000 */, r0
    *IMUL.i32 t0, t0, 0x00000018 /* 0.000000 */
    +IADD.s32 r0:t1, t1, t
    *IMUL.i32 t0, r61, 0x00000018 /* 0.000000 */
    +NOP t1
    *NOP t0
    +IADD.s32 r1:t1, u0.w0, t0
    *NOP t0
    +IADD.s32 r0:t1, u0.w1, r0
    *NOP t0
    +ICMP.u32.gt t1, u0.w0, r1
    *NOP t0
    +IADD.s32 r0:t1, t1, r0
    *NOP t0
    +LOAD.i32 t1, r1, t1, @r2
}

clause_11:
ds(0) nbb load ncph next_store dwb(0) 
{
    *NOP t0
    +IADD.s32 r3:t1, 0x00000004 /* 0.000000 */, r1
    *NOP t0
    +ICMP.u32.gt t1, r1, t1
    *NOP t0
    +IADD.s32 t1, t1, r0
    *NOP t0
    +LOAD.i32 t1, r3, t1, @r0
}

clause_15:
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
ds(0) nbb ncph next_load dwb(0) 
{
    *NOP t0
    +U16_TO_U32 t1, r61
    *IMUL.i32 t0, t1, 0x00000018 /* 0.000000 */
    +NOP t1
    *U16_TO_U32 t0, t0.h1
    +U16_TO_U32 t1, r61.h1
    *IMUL.i32 t0, t1, 0x00000018 /* 0.000000 */
    +IADD.s32 t1, t, t0
    *NOP t0
    +U16_TO_U32 t1, t1.h1
    *ARSHIFT.i32 t0, r61, #0, 0x0000001f /* 0.000000 */
    +IADD.s32 t1, 0x00000000 /* 0.000000 */, t1
    *IMUL.i32 t0, t0, 0x00000018 /* 0.000000 */
    +IADD.s32 r0:t1, t1, t
    *IMUL.i32 r1:t0, r61, 0x00000018 /* 0.000000 */
    +NOP t1
}

clause_7:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r1:t1, u0.w0, r1
    *NOP t0
    +IADD.s32 r0:t1, u0.w1, r0
    *NOP t0
    +ICMP.u32.gt t1, u0.w0, r1
    *NOP t0
    +IADD.s32 r0:t1, t1, r0
    *NOP t0
    +IADD.s32 r2:t1, r1, 0x00000008 /* 0.000000 */
    *NOP t0
    +ICMP.u32.gt t1, r1, t1
    *NOP t0
    +IADD.s32 r0:t1, t1, r0
    *NOP t0
    +LOAD.i32 t1, r2, t1, @r3
}

clause_13:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r4:t1, 0x0000000c /* 0.000000 */, r1
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r0
    *NOP t0
    +LOAD.i32 t1, r4, t1, @r4
}

clause_17:
ds(0) nbb load ncph next_load dwb(0) 
{
    *NOP t0
    +IADD.s32 r5:t1, 0x00000010 /* 0.000000 */, r1
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r0
    *NOP t0
    +LOAD.i32 t1, r5, t1, @r5
}

clause_21:
ds(0) nbb load ncph next_attr 
{
    *NOP t0
    +IADD.s32 r1:t1, 0x00000014 /* 0.000000 */, r1
    *NOP t0
    +ICMP.u32.gt t1, r2, t1
    *NOP t0
    +IADD.s32 t1, t1, r0
    *NOP t0
    +LOAD.i32 t1, r1, t1, @r0
}

clause_25:
ds(0) nbb attr ncph next_store dwb(0) 
{
    *NOP t0
    +LEA_ATTR_IMM.f32 t1, r61, r62, attribute_index:1, @r6
}

clause_26:
ds(0) eos store 
{
    *NOP t0
    +MOV.i32 r1:t1, r3
    *MOV.i32 r2:t0, r4
    +MOV.i32 r3:t1, r5
    *NOP t0
    +MOV.i32 r4:t1, r0
    *NOP t0
    +ST_CVT.v4 t1, r6, r7, r8, @r1
}


== fragment ==
clause_0:
ds(0) nbb atest td ncph next_blend dwb(0, 6, 7) 
{
    *FMA.f32 r3:t0, r3, u2.w1, #0.neg
    +NOP t1
    *NOP t0
    +ATEST r60:t1, r60, t0, @r60
}

clause_2:
ds(0) eos blend td 
{
    *FMA.f32 r0:t0, r0, u1.w0, #0.neg
    +NOP t1
    *FMA.f32 r1:t0, r1, u1.w1, #0.neg
    +NOP t1
    *FMA.f32 r2:t0, r2, u2.w0, #0.neg
    +NOP t1
    *NOP t0
    +BLEND r48:t1, r60, blend_descriptor_0.x, blend_descriptor_0.y, @r0
}


