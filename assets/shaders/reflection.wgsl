// SPDX-License-Identifier: AGPL-3.0-or-later
enable wgpu_ray_query;
@group(0) @binding(8) var bank: acceleration_structure;
@group(0) @binding(9) var<storage,read> pigments:array<u32>;

fn mirror_sample(p:vec3f,d:vec3f,sky:vec3f,range:f32)->vec3f{
    if(range<=0.01 || d.y<0.){return sky;}
    var q:ray_query;
    rayQueryInitialize(&q,bank,RayDesc(0u,255u,0.008,range,p,d));
    // All the reflecting surfaces in the acceleration structure are opaque.
    _ = rayQueryProceed(&q);
    let hit=rayQueryGetCommittedIntersection(&q);
    if(hit.kind==0u){return sky;}
    let color=unpack4x8unorm(pigments[hit.instance_custom_data+hit.primitive_index]);
    let distance_fade=smoothstep(range*0.68,range,hit.t);
    let shade=sunlit(p+d*hit.t,vec3f(0.,1.,0.));
    let lit=color.rgb*(vec3f(0.82,0.85,0.95)+shade*vec3f(0.27,0.22,0.13))+color.a*vec3f(0.54,0.38,0.18);
    return mix(lit,sky,distance_fade);
}
