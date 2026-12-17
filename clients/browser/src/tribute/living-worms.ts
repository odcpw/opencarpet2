import * as THREE from 'three';
import type { WorldSprite } from '../original-world-data';
import type { BiomePalette } from './atmosphere';
import { SHORE_DISTANCE_STEPS_PER_TILE } from './shore-distance';
import { spellLightUniformsGlsl, type CaveLightField, type SpellLights } from './world-lighting';

const TURN=2*Math.PI;

// Each published segment has its own height, contact, and heading. Never
// reconstruct a chain from surrounding actors or fill in a missing segment.
export function wormPart(row: WorldSprite) {
  if (row.baseTmap===30 && row.renderParameter===88) return 'head';
  if (row.baseTmap===66 && row.renderParameter>=89 && row.renderParameter<=104) return 'ring';
  return undefined;
}

// Read the dorsal colour from the supplied bank. Skip the bright red
// marking, black belly and transparent border. Night banks can be blue.
function shellColor(result:THREE.Vector3, pixels:Uint8Array, palette:Uint8Array) {
  let r=0,g=0,b=0;
  for(let i=0;i<pixels.length/2;i++) {
    const n=pixels[i]!*3;
    if (!n) continue;
    const red=palette[n]!, green=palette[n+1]!, blue=palette[n+2]!;
    if (red>green*1.8 || green<24) continue;
    const weight=green*green;
    r+=red*weight; g+=green*weight; b+=blue*weight;
  }
  if (g>0) result.set(r,g,b).multiplyScalar(.725/Math.max(r,g,b));
}

// A transverse section is [depth, elevation, width radius, height radius,
// optional lateral shift]. Front is local -Z, the foot sits on local Y=0.
type Section=readonly [number,number,number,number,number?];
function anatomy(head:boolean) {
  const xyz:number[]=[], index:number[]=[], surface:number[]=[];
  function sweep(rings:readonly Section[],sectors:number,part:number,side=0) {
    const start=xyz.length/3;
    for(let k=0;k<rings.length;k++) {
      const [z,y,rx,ry,shift=0]=rings[k]!;
      for (let i=0;i<sectors;i++) {
        const angle=i*TURN/sectors;
        const x=Math.sin(angle), up=Math.cos(angle);
        const ribs=part===0 ? 1+.013*Math.cos(8*angle)+.017*Math.cos(4*angle) : 1;
        xyz.push(shift+x*rx*ribs,y+up*ry*ribs,z);
        surface.push(part,side,up,k/(rings.length-1));
        if(k===0) continue;
        const a=start+(k-1)*sectors+i,b=start+(k-1)*sectors+(i+1)%sectors;
        index.push(a,a+sectors,b,b,a+sectors,b+sectors);
      }
    }
  }

  if (head) {
    sweep([[-.66,.37,.012,.012],[-.59,.46,.32,.27],[-.4,.51,.456,.38],[-.16,.52,.53,.436],
      [.09,.51,.53,.43],[.27,.48,.483,.384],[.33,.47,.454,.355],[.35,.46,.39,.326],
      [.49,.45,.391,.29],[.56,.445,.018,.012]],26,0);
    // Recessed eye socket and a separate convex, lacquered cornea.
    sweep([[-.64,.705,.06,.044],[-.59,.713,.209,.171],[-.52,.724,.225,.195],
      [-.36,.739,.192,.151],[-.29,.74,.042,.035]],20,1);
    sweep([[-.708,.736,.006,.005],[-.683,.744,.095,.092],[-.626,.747,.154,.149],
      [-.541,.749,.171,.167],[-.48,.728,.138,.14],[-.411,.717,.04,.06]],22,2);
    for(const side of [-1,1]) {
      sweep([[-1.66,.37,.006,.005,.086*side],[-1.56,.337,.054,.048,.24*side],
        [-1.34,.311,.096,.083,.365*side],[-1.07,.339,.128,.117,.419*side],
        [-.8,.408,.156,.152,.406*side],[-.62,.43,.162,.159,.36*side],
        [-.55,.437,.134,.149,.359*side],[-.43,.429,.188,.19,.351*side],
        [-.26,.41,.123,.125,.323*side],[-.21,.401,.004,.008,.3*side]],14,3,side);
    }
  } else {
    sweep([[-.638,.468,.015,.018],[-.551,.473,.293,.287],[-.486,.477,.379,.341],
      [-.389,.469,.437,.39],[-.337,.474,.461,.405],[-.31,.474,.436,.383],
      [-.232,.478,.518,.463],[-.051,.474,.568,.488],[.158,.454,.556,.472],
      [.273,.449,.495,.437],[.333,.456,.46,.413],[.364,.459,.398,.36],
      [.473,.453,.372,.331],[.596,.446,.252,.216],[.647,.451,.018,.018]],18,0);
  }

  const geo=new THREE.BufferGeometry();
  geo.setAttribute('position',new THREE.Float32BufferAttribute(xyz,3));
  geo.setAttribute('surface',new THREE.Float32BufferAttribute(surface,4));
  geo.setIndex(index);
  geo.computeVertexNormals();
  return geo;
}

const vertexShader=`
  attribute vec4 surface;
  varying vec3 world,normalW,local;
  varying vec4 part;
  flat varying vec3 fore;
  flat varying float seed;
  uniform bool reflectionPass;
  uniform float time;
  void main() {
    if(reflectionPass && instanceColor.b>.5) {
      gl_Position=vec4(2.,2.,2.,1.);
      return;
    }
    vec3 p=position;
    if(surface.x>2.5) {
      float hinge=1.-smoothstep(-1.66,-.51,p.z);
      p.x+=surface.y*hinge*(.027+.078*sin(time*4.1+instanceColor.r*45.));
    }
    part=surface;
    fore=normalize(instanceMatrix[2].xyz);
    seed=instanceColor.r;
    local=position;
    normalW=mat3(instanceMatrix)*normal;
    world=(instanceMatrix*vec4(p,1.)).xyz;
    gl_Position=projectionMatrix*viewMatrix*vec4(world,1.);
  }
`;
const fragmentShader=`
  varying vec3 world,normalW,local;
  varying vec4 part;
  flat varying vec3 fore;
  flat varying float seed;
  uniform vec3 shell, sun, sunColor, fog;
  uniform float density, night;
  uniform sampler2D erosion, lightMap, shore;
  ${spellLightUniformsGlsl}

  void main() {
    vec3 n=normalize(normalW), v=normalize(cameraPosition-world);
    vec2 uv=local.xz+local.y*vec2(.37,.62);
    uv+=seed*vec2(4.73,8.13);
    vec4 pits=texture2D(erosion,uv*.98);
    vec4 grain=texture2D(erosion,uv*3.31);
    float arch=local.z+.112*local.x*local.x;
    float ridge=sin(119.*arch+3.6*local.y+3.*pits.a);
    float fissure=1.-smoothstep(.013,.096,grain.r);
    float near=1.-smoothstep(.009,.043,fwidth(local.z)+fwidth(local.x));
    float top=smoothstep(-.36,.5,part.z);
    vec3 base=mix(vec3(.103,.053,.032),mix(shell,vec3(.47,.374,.203),.116),top);
    float grazing=pow(1.-clamp(dot(n,v),0.,1.),3.);
    vec3 lateral=cross(vec3(0.,1.,0.),fore);
    float rough=.44,coat=.35,emit=0.;
    if (part.x<.5) {
      float bend=arch+.021*(pits.a-.5);
      // A hard polished margin overlaps a dark, flexible intersegment.
      float collar=abs(bend-.242);
      float brass=1.-smoothstep(.008,.027,collar);
      float joint=1.-smoothstep(.016,.057,abs(bend-.313));
      base=mix(base,vec3(.64,.406,.182),.74*brass);
      base*=1.-.67*joint;
      n=normalize(n+fore*(.16*brass-.21*joint));
      base*=.57+.43*smoothstep(-.45,-.19,bend);
      base*=1.-.33*smoothstep(.19,.41,bend);
      #ifndef HEAD
        float spot=length(vec2(local.x*3.88,(local.z+.03)*3.64));
        spot+=.115*(pits.a-.5)+.057*(grain.g-.5);
        float enamel=(1.-smoothstep(.864,1.,spot))*top;
        float lip=(1.-smoothstep(.013,.095,abs(spot-1.)))*top;
        base=mix(base,vec3(.164,.052,.017),lip);
        vec3 pigment=mix(vec3(.23,.022,.009),vec3(.788,.076,.023),
          (.48+.55*grain.g)*(1.-.46*smoothstep(.42,.92,spot)));
        base=mix(base,pigment,enamel);
        n=normalize(n+(fore*(local.z+.03)+lateral*local.x)*enamel*1.29);
        rough-=.135*enamel;
        emit=.076*enamel;
      #endif
      float lateralBand=abs(part.z-.035);
      float row=abs(fract(arch*10.)-.5);
      float pores=1.-smoothstep(.082,.162,length(vec2(lateralBand*1.56,row)));
      base*=1.-.73*pores*near;
      base*=.89+near*(.059*ridge+.36*(pits.b-.5)+.31*(grain.g-.5)-.23*fissure);
      n=normalize(n+near*((grain.rgb-.5)*.152+fore*.086*ridge));
      rough+=.065*(grain.g-.5)-.076*brass;
      coat+=.16*top+.25*brass;
    } else if (part.x<1.5) {
      base=vec3(.107,.045,.018);
      rough=.34;
    } else if (part.x<2.5) {
      vec2 facet=uv*69.;
      facet.x+=.5*mod(floor(facet.y),2.);
      base=vec3(.89,.044,.014)*(.58+.38*part.z);
      base+=vec3(.72,.44,.27)*smoothstep(.96,.996,dot(n,normalize(v+vec3(-.36,.47,0.))));
      base*=1.-.42*near*smoothstep(.28,.51,length(fract(facet)-.5));
      rough=.19; coat=.92; emit=.44;
    } else {
      float tip=1.-smoothstep(-1.66,-.77,local.z);
      base=mix(shell*.72,vec3(.975,.726,.416),tip);
      float veins=sin(197.*local.y+3.*pits.b+6.*grain.a);
      base*=.83+near*(.043*ridge+.095*veins+.47*(pits.g-.5));
      n=normalize(n+.12*near*(grain.rgb-.5));
      rough=.32; coat=.48;
    }

    vec3 light=normalize(sun);
    float incidence=dot(n,light);
    float cosine=clamp(dot(n,v),0.,1.);
    vec3 halfLight=normalize(v+light);
    // Trowbridge-Reitz distribution with a dielectric surface layer above
    // the diffuse pigment. The eye has a much tighter highlight than horn.
    float nh=max(0.,dot(n,halfLight)),alpha=rough*rough;
    float den=nh*nh*(alpha*alpha-1.)+1.;
    float spec=alpha*alpha/max(.00001,3.14159*den*den);
    float fresnel=.044+.956*pow(1.-cosine,5.);
    vec4 flux=vec4(1.,0.,0.,0.);
    #ifdef LOCAL_LIGHT
      flux=texture2D(lightMap,world.xz/1024.+.5/256.);
    #endif
    vec3 key=sunColor*(.46+.54*flux.r);
    vec3 diffuse=mix(vec3(.48,.492,.506),vec3(.246,.345,.53),night)*(.73+.26*n.y);
    diffuse+=vec3(.22,.117,.067)*flux.g+vec3(.31,.094,.018)*flux.a;
    #ifdef CAVE
      float distanceFromLava=texture2D(shore,world.xz/1024.).g*${4*255/SHORE_DISTANCE_STEPS_PER_TILE};
      diffuse+=vec3(1.,.256,.084)*(1.-smoothstep(0.,21.,length(vec2(world.y,distanceFromLava))))*(.49+max(0.,-n.y));
    #endif
    diffuse+=key*(.76*max(0.,.16+.84*incidence));
    vec3 gloss=key*min(.9,coat*spec*fresnel)*max(0.,incidence);
    gloss+=vec3(.34,.51,.62)*coat*fresnel*(.43+.57*n.y);
    for(int i=0;i<4;i++){
      if(i>=activeLights) break;
      vec3 delta=spellLightPos[i]-world;
      float d2=dot(delta,delta);
      vec3 ray=delta*inversesqrt(d2+.001);
      vec3 source=spellLightColor[i]/(1.+.062*d2);
      diffuse+=source*(.14+max(0.,dot(ray,n)));
      gloss+=source*pow(max(0.,dot(reflect(-ray,n),v)),28.)*coat;
    }
    float skyReflection=pow(max(0.,reflect(-v,n).y),9.);
    gloss+=vec3(.28,.37,.51)*(.16+.64*coat)*skyReflection*(.46+.54*flux.r);
    gloss+=key*.17*grazing*max(0.,dot(-v,light));
    vec3 color=base*(diffuse+emit)+gloss;
    float mist=density*length(world-cameraPosition);
    gl_FragColor=vec4(mix(color,fog,1.-exp(-mist*mist)),1.);
  }
`;

export class LivingWorms {
  private readonly head:THREE.InstancedMesh;
  private readonly segment:THREE.InstancedMesh;
  private readonly pose=new THREE.Object3D();
  private readonly tint=new THREE.Color();
  private readonly uniforms;
  private sampled=false;

  constructor(scene:THREE.Scene,lights:SpellLights,erosion:THREE.Texture,field?:THREE.Texture,cave?:CaveLightField) {
    this.uniforms={
      ...lights.uniforms, erosion:{value:erosion}, lightMap:{value:field??null},
      shore:cave?.uniforms.lavaShore??{value:null},
      shell:{value:new THREE.Vector3(.692,.46,.085)}, sun:{value:new THREE.Vector3()}, sunColor:{value:new THREE.Vector3()},
      density:{value:0}, fog:{value:new THREE.Color()}, night:{value:0},
      reflectionPass:{value:false},time:{value:0},
    };
    const create=(head:boolean)=>{
      const material=new THREE.ShaderMaterial({
        defines:{...(head?{HEAD:1}:{}),...(field?{LOCAL_LIGHT:1}:{}),...(cave?{CAVE:1}:{})},
        vertexShader,fragmentShader,uniforms:this.uniforms,
      });
      const mesh=new THREE.InstancedMesh(anatomy(head),material,head?32:384);
      mesh.name=head?'Worm heads':'Worm segments';
      mesh.visible=false;
      mesh.frustumCulled=false;
      mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
      mesh.count=0;
      scene.add(mesh);
      return mesh;
    };
    this.head=create(true);
    this.segment=create(false);
  }

  begin(palette:BiomePalette,seconds:number) {
    this.head.count=this.segment.count=0;
    const u=this.uniforms;
    u.sun.value.set(...palette.sunDir);
    u.sunColor.value.set(...palette.sunColor);
    u.fog.value.setHex(palette.fogColor,palette.isCave?THREE.LinearSRGBColorSpace:THREE.SRGBColorSpace);
    u.night.value=Number(palette.biome!=='day');
    u.density.value=palette.fogDensity;
    u.time.value=seconds;
    this.sampled=false;
  }

  place(row:WorldSprite,pos:THREE.Vector3,eye:THREE.Vector3,noReflection:boolean,pixels:Uint8Array,palette:Uint8Array) {
    const part=wormPart(row);
    if(!part || row.pixelMode>1 || pos.distanceToSquared(eye)>96*96) return false;
    const batch=part==='head'?this.head:this.segment;
    if(batch.count>=batch.instanceMatrix.count) return false;
    if(!this.sampled && part==='ring') {
      shellColor(this.uniforms.shell.value,pixels,palette);
      this.sampled=true;
    }
    this.pose.position.copy(pos);
    this.pose.rotation.y=-row.yaw*TURN/2048;
    this.pose.scale.setScalar(row.height/64);
    this.pose.updateMatrix();
    batch.setMatrixAt(batch.count,this.pose.matrix);
    this.tint.setRGB((row.entity*37%53)/53,0,Number(noReflection));
    batch.setColorAt(batch.count++,this.tint);
    return true;
  }

  finish() {
    for (const m of [this.head,this.segment]) {
      m.visible=m.count>0;
      if (m.visible) m.instanceColor!.needsUpdate=m.instanceMatrix.needsUpdate=true;
    }
  }

  setReflectionPass(value:boolean) { this.uniforms.reflectionPass.value=value; }

  dispose() {
    for (const mesh of [this.head,this.segment]) {
      mesh.removeFromParent();
      mesh.dispose(); mesh.geometry.dispose();
      (mesh.material as THREE.ShaderMaterial).dispose();
    }
  }
}
