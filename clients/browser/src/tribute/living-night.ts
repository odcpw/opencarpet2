import * as THREE from 'three';

// A small height field for the apparent lunar disc. Broad basins are
// smoother and darker than the chalky ground around their raised rims.
export function lunarSurface() {
  const size=192, n=size*size;
  const relief=new Float32Array(n), basalt=new Float32Array(n);
  let seed=974617;
  const roll=()=>((seed=Math.imul(seed,1664525)+1013904223)>>>0)/4294967296;
  for(let i=0;i<n;i++)relief[i]=roll()*.085;
  for(let j=0;j<730;j++){
    const x=roll()*size,y=roll()*size,r=1.3+Math.pow(1-j/730,35)*31;
    const m=1.36*r,turn=roll()*6.283;
    const deposit=r>11?.12+.62*roll():0;
    const depth=Math.min(.94,.09*r);
    for(let z=Math.max(0,Math.floor(y-m));z<=Math.min(size-1,y+m);z++){
      for(let u=Math.max(0,Math.floor(x-m));u<=Math.min(size-1,x+m);u++){
        const k=z*size+u;
        const a=(u-x)/r,b=(z-y)/r;
        const d=Math.hypot(a,b)+.044*Math.sin(4*a+8*b+turn)+.028*Math.sin(11*a-5*b);
        const rim=Math.exp(-((d-1)**2)*104);
        const basin=1-THREE.MathUtils.smoothstep(d,.58,1);
        relief[k]!+=depth*(rim*.48-basin*.64);
        basalt[k]=Math.max(basalt[k]!,deposit*basin);
      }
    }
  }
  const pixels=new Uint8ClampedArray(n*4);
  for(let k=0;k<n;k++){
    const h=relief[k]!;
    pixels[4*k]=127.5+116*(h-(relief[k+1]??h));
    pixels[4*k+1]=127.5+116*(h-(relief[k+size]??h));
    pixels[4*k+2]=225-131*basalt[k]!+34*h+26*(roll()-.5);
    pixels[4*k+3]=255;
  }
  const texture=new THREE.DataTexture(new Uint8Array(pixels.buffer),size,size);
  texture.magFilter=THREE.LinearFilter;
  texture.minFilter=THREE.LinearMipmapLinearFilter;
  texture.generateMipmaps=texture.needsUpdate=true;
  return texture;
}

export const nightGlsl=/* glsl */`
  uniform sampler2D lunar;
  // Stereographic coordinates keep star images round at the horizon.
  vec3 starlight(vec2 pos, float pixel, float threshold) {
    vec2 tile=floor(pos);
    float u=lattice(tile);
    if(u<threshold)return vec3(0.);
    vec2 sub=vec2(lattice(tile+8.5),lattice(tile.yx+35.5));
    vec2 gap=fract(pos)-(.21+.58*sub);
    float brightness=(u-threshold)/(1.-threshold);
    float radius=.033+.069*brightness*brightness;
    float variance=radius*radius+.25*pixel*pixel;
    float flux=radius*radius/variance;
    float t=dot(gap,gap)/variance;
    float spike=exp(-t)+.071*exp(-t*.19);
    float flicker=.89+.11*sin(time*1.4+sub.x*517.);
    vec3 tint=mix(vec3(.50,.73,1.),vec3(1.,.85,.67),smoothstep(.42,.79,sub.y));
    return tint*spike*flux*(.27+brightness)*flicker;
  }

  vec3 nightSky(vec3 d,vec3 sky,float alignment,float disc) {
    float transmission=smoothstep(.05,.35,d.y);
    vec2 uv=d.xz/(1.+max(0.,d.y));
    vec2 dx=dFdx(uv),dy=dFdy(uv);
    float px=sqrt(max(dot(dx,dx),dot(dy,dy)));
    float latitude=dot(d,normalize(vec3(.54,.44,.70)));
    vec3 dust=textureGrad(weather,uv*1.19,dx*1.19,dy*1.19).rgb;
    vec3 knots=textureGrad(weather,uv*4.7,dx*4.7,dy*4.7).rgb;
    float band=latitude+.091*(dust.r-.5)+.041*(knots.g-.5);
    float lane=band+.018+.024*(knots.r-.5);
    float gap=1.-.86*exp(-1180.*lane*lane);
    float flux=exp(-36.*band*band)*(.26+.69*dust.g+.52*knots.b);
    vec3 stars=starlight(uv*98.,px*98.,.989);
    stars+=starlight(uv*231.+11.,px*231.,.971)*(.21+.37*flux*gap);
    vec3 gas=mix(vec3(.038,.087,.17),vec3(.165,.132,.126),knots.r);
    sky+=(1.-disc)*transmission*starStrength*(stars+gas*flux*gap*(.45+.62*dust.b));
    float sunward=max(alignment,0.);
    sky+=vec3(.21,.43,.57)*(.22*pow(sunward,25.)+.32*pow(sunward,285.));
    // Reconstruct the near hemisphere, then light its relief with a
    // grazing sun. Dark maria remain faintly visible in earthshine.
    vec3 east=normalize(vec3(-sunDir.z,0.,sunDir.x));
    vec3 north=cross(east,sunDir);
    vec2 p=vec2(dot(east,d),dot(north,d))*(1./.03162);
    vec2 rx=dFdx(p)*.5,ry=dFdy(p)*.5;
    if(disc>0.){
      float z=sqrt(max(0.,1.-dot(p,p)));
      vec3 rock=textureGrad(lunar,p*.5+.5,rx,ry).rgb;
      vec3 n=normalize(vec3(p+(rock.rg-.5)*.96*z,z));
      float inc=max(0.,dot(n,normalize(vec3(-.84,-.31,-.303))));
      float lunarPhase=inc/max(.008,inc+n.z);
      vec3 earth=vec3(.016,.028,.042)*(.47+.72*rock.b)*smoothstep(.0,.37,z);
      vec3 glow=vec3(1.28,1.42,1.52)*sqrt(lunarPhase)*(.39+.89*rock.b);
      // The near atmosphere is in front of the unlit hemisphere too.
      sky+=disc*(earth+glow*(1.-.36*sky));
    }
    return sky;
  }
`;
