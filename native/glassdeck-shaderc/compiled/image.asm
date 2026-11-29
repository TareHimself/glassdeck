== vertex: position ==
clause_0:
ds(0) nbb ncph next_store dwb(0) 
{
    *NOP t0
    +MOV.i32 r1:t1, u3.w1
    *NOP t0
    +ICMP.i32.m1.eq t1, r61, 0x00000001 /* 0.000000 */
    *NOP t0
    +MUX.i32 t1, 0xbf800000 /* -1.000000 */, 0x40400000 /* 3.000000 */, t1
    *FMA.f32 r0:t0, t1, u2.w0, r1
    +NOP t1
}

clause_4:
ds(0) eos store 
{
    *NOP t0
    +MOV.i32 r2:t1, u4.w0
    *NOP t0
    +ICMP.i32.m1.eq t1, r61, 0x00000002 /* 0.000000 */
    *NOP t0
    +MUX.i32 t1, 0xbf800000 /* -1.000000 */, 0x40400000 /* 3.000000 */, t1
    *FMA.f32 r1:t0, t1, u2.w1, r2
    +NOP t1
    *NOP t0
    +MOV.i32 r5:t1, u4.w1
    *MOV.i32 r3:t0, r0
    +MOV.i32 t1, 0x3f800000 /* 1.000000 */
    *MOV.i32 r4:t0, r1
    +MOV.i32 r6:t1, t1
    *NOP t0
    +ST_CVT.v4 t1, r58, r59, 0x0105e000 /* 0.000000 */, @r3
}


== fragment ==
clause_0:
ds(0) nbb r_uncond ncph 
{
    *NOP t0
    +U16_TO_F32 t1, r59.h1
    *FADD.f32 r1:t0, t1, 0x3f000000 /* 0.500000 */
    +U16_TO_F32 r2:t1, r59
    *MOV.i32 t0, #0
    +ICMP.i32.m1.eq t1, u1.w0, t
    *FADD.f32 r2:t0, r2, 0x3f000000 /* 0.500000 */
    +BRANCHZ.i16.eq t1, t1.h0, clause_6
}

clause_4:
ds(0) nbb r_uncond next_tex 
{
    *MOV.i32 r0:t0, r2
    +JUMP t1, clause_8
}

clause_6:
ds(0) nbb r_uncond ncph next_tex 
{
    *NOP t0
    +FADD.f32 r0:t1, u0.w0, r2.neg
    *NOP t0
    +FADD.f32 r1:t1, u0.w1, r1.neg
}

clause_8:
ds(0) nbb tex ncph next_atest dwb(6) 
{
    *NOP t0
    +FRCP.f32 t1, u0.w0
    *FMA.f32 t0, r0, t1, #0.neg
    +FRCP.f32 t1, u0.w1
    *FMA.f32 t0, r1, t1, #0.neg
    +TEXS_2D.f32.skip.computed_lod t1, t0, t, texture_index:0, sampler_index:0, @r0
}

clause_11:
ds(0) nbb atest td ncph next_blend dwb(0, 6, 7) 
{
    *NOP t0
    +MOV.i32 t1, 0x3f800000 /* 1.000000 */
    *NOP t0
    +ATEST r60:t1, r60, t1, @r60
}

clause_14:
ds(0) eos blend td 
{
    *NOP t0
    +MOV.i32 r3:t1, 0x3f800000 /* 1.000000 */
    *NOP t0
    +BLEND r48:t1, r60, blend_descriptor_0.x, blend_descriptor_0.y, @r0
}


