// SPDX-License-Identifier: AGPL-3.0-or-later
// Seven indexed vertices per fibre, in three tapered sections. The centre
// line lives in world space. Only the width of the shaft faces the lens.
@vertex fn strands(@builtin(vertex_index) id:u32,
                   @location(0) root:vec4f, @location(1) axis:vec4f,
                   @location(2) skin:vec4f, @location(3) pigment:vec4f)->Out {
    let hair=f32(id/7u);
    let j=id%7u;
    let t=f32(j/2u)/3.;
    let side=select(-1.,1.,j%2u==1u)*(1.-t);
    // Sampling by guide and shaft keeps the distribution fixed across
    // animation, camera motion, partial fans and back-face rejection.
    let key=vec2f(root.w,hair);
    let a=hash(key+0.12);
    let b=hash(key+39.71);
    let d=hash(key+15.35);
    let n=skin.xyz;
    let across=normalize(cross(n,axis.xyz));
    let forward=cross(across,n);
    let len=length(axis.xyz);
    let width=axis.w;
    let growth=smoothstep(0.,1.,pigment.w-hair);
    let jitter=across*(a-0.5)+forward*(b-0.5);
    let start=root.xyz+jitter*min(width*3.1,len*0.68)-n*width*0.19;

    // Short, springy undercoat mixed with longer guard hairs. The roots
    // emerge upright and curve into the direction of the comb at the tip.
    let reach=(0.56+0.69*d)*growth;
    let gust=sin(dot(root.xyz,vec3f(2.4,4.,1.1))+3.7*c.eye.w);
    let drift=vec3f(0.073*gust,0.19*skin.w-0.064,0.034*gust)*smoothstep(0.006,0.042,len);
    let arch=n*(0.39+0.28*b)+across*(0.16*d-0.08);
    let direction=axis.xyz+len*(n*(0.035+0.19*a)+jitter*0.32);
    let point=start+reach*t*(direction+len*(arch*(1.-t)+drift*t));
    let tangent=normalize(direction+len*(arch*(1.-2.*t)+drift*2.*t));
    let edge=cross(tangent,c.eye.xyz-point);
    let ribbon=edge*inverseSqrt(max(1.e-9,dot(edge,edge)));
    var o:Out;
    o.p=point+ribbon*side*(0.24+0.13*b)*width*growth;
    o.clip=c.vp*vec4f(o.p,1.);
    o.n=normalize(n+across*(0.27*a-0.13)+forward*0.09*t);
    o.uv=vec2f(side,t);
    o.local=tangent;
    o.tint=vec4f(pigment.rgb*(0.78+0.23*b+0.29*t),0.);
    o.kind=48u;
    o.zone=0u;
    return o;
}
