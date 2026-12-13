// Crest compositor: one textured quad per draw call.
// The quad's four corners are generated from SV_VertexID (triangle strip),
// so no vertex buffer is needed.

cbuffer Draw : register(b0)
{
    float4 row0;    // a, c, tx  — x' = a·x + c·y + tx   (target pixels)
    float4 row1;    // b, d, ty  — y' = b·x + d·y + ty
    float4 uv;      // u0, v0, u1, v1
    float4 params;  // 2/width, -2/height, opacity, opaque (1 = ignore source alpha)
};

Texture2D tex : register(t0);
SamplerState samp : register(s0);

struct VSOut
{
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

VSOut vs_main(uint id : SV_VertexID)
{
    float2 p = float2(id & 1, id >> 1);           // (0,0) (1,0) (0,1) (1,1)
    float3 h = float3(p, 1.0);
    float2 q = float2(dot(row0.xyz, h), dot(row1.xyz, h));
    VSOut o;
    o.pos = float4(q.x * params.x - 1.0, q.y * params.y + 1.0, 0.0, 1.0);
    o.uv = lerp(uv.xy, uv.zw, p);
    return o;
}

float4 ps_main(VSOut i) : SV_Target
{
    float4 c = tex.Sample(samp, i.uv);
    if (params.w > 0.5)
        c.a = 1.0;
    return c * params.z;   // premultiplied alpha
}
