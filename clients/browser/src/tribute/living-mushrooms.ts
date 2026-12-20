import * as THREE from 'three';
import type { WorldSprite } from '../original-world-data';
import type { BiomePalette } from './atmosphere';
import { CaveColonies } from './cave-colonies';
import { mushroomGeometry, mushroomSkin } from './fungal-tissue';
import { caveLightingGlsl, isLivingMushroom, spellLightUniformsGlsl, type CaveLightField, type SpellLights } from './world-lighting';

const capacity=96;
export class LivingMushrooms {
  private readonly mesh: THREE.InstancedMesh<THREE.BufferGeometry,THREE.ShaderMaterial>;
  private readonly matrix=new THREE.Matrix4();
  private readonly scale=new THREE.Vector3();
  private readonly haze={value:new THREE.Color()};
  private readonly density={value:0};
  private readonly skin=mushroomSkin();
  readonly colonies=new CaveColonies();

  constructor(scene:THREE.Scene,lights:SpellLights,cave:CaveLightField) {
    const material=new THREE.ShaderMaterial({
      uniforms:{ ...lights.uniforms,...cave.uniforms,haze:this.haze,density:this.density,skin:{value:this.skin} },
      toneMapped:false,
      defines:{LIVING_WORLD:1},
      vertexShader:`
        attribute vec4 tissue;
        varying vec3 world,norm,tangent;
        varying vec4 layer;
        varying vec2 habit;
        varying float level;
        void main(){
          mat3 basis=mat3(instanceMatrix);
          vec3 scale=vec3(length(basis[0]),length(basis[1]),length(basis[2]));
          vec2 key=basis[0].xz/scale.x;
          float age=smoothstep(1.48,4.05,scale.y);
          vec3 p=position;
          // Stalk and cap bend together. Small caps retain a closed skirt.
          // The terminal bud and the anchor keep the original unit height.
          float head=smoothstep(.28,.45,p.y);
          float rim=head*(1.-smoothstep(.49,.97,p.y));
          float arch=p.y*(1.-p.y);
          p.y+=rim*((age-.5)*.084+.17*dot(p.xz,key));
          p.xz+=key*arch*.265;
          p.xz*=1.+(.14-.22*age)*(1.-head)+head*(.10*key.y-.066*(1.-age));
          world=(instanceMatrix*vec4(p,1.)).xyz;
          vec3 shadeN=normal;
          shadeN.xz-=normal.y*rim*.17*key;
          shadeN.y-=dot(normal.xz,key)*(1.-position.y*2.)*.265;
          norm=basis*(shadeN/(scale*scale));
          float a=tissue.x*6.2831853;
          tangent=normalize(basis*vec3(cos(a),0.,-sin(a)));
          habit=vec2(key.x,age);
          layer=tissue;
          level=position.y;
          gl_Position=projectionMatrix*viewMatrix*vec4(world,1.);
        }`,
      fragmentShader:`
        varying vec3 world,norm,tangent;
        varying vec4 layer;
        varying vec2 habit;
        varying float level;
        uniform vec3 haze;
        uniform float density;
        uniform sampler2D skin;
        ${spellLightUniformsGlsl}
        ${caveLightingGlsl}
        void main(){
          vec3 outward=normalize(norm), v=normalize(cameraPosition-world);
          float gills=smoothstep(.13,.92,layer.z)*(1.-smoothstep(1.16,1.74,layer.z));
          float cap=smoothstep(1.33,1.87,layer.z);
          float a=layer.x*6.2831853, height=layer.y;
          float edge=1.-smoothstep(.01,.26,height);
          float crown=1.-smoothstep(.78,.986,height);
          float seed=habit.x;
          vec2 uv=vec2(layer.x+seed*.64,height);
          vec4 skin1=texture2D(skin,uv);
          vec4 skin2=texture2D(skin,uv*vec2(3.,.75)+vec2(.5*seed,.14));
          vec2 grit=(skin1.rg-.5)+.42*(skin2.rg-.5);
          float grain=(skin1.b-.5)+.43*(skin2.b-.5);
          vec3 t=normalize(tangent);
          vec3 n=normalize(outward+(.12+.25*cap)*crown*
            (t*grit.x+cross(outward,t)*grit.y));
          float smoothness=1.-min(1.,length(fwidth(layer.xy))*28.);
          float fibre=sin(43.*a+1.7*sin(7.*a+height)+3.*height);
          float fluting=sin(86.*a+1.5*sin(15.*a-3.*height));
          float veins=.5+.31*fibre+.19*fluting;

          // Fibrils on the flared base, pale above the shadowed substrate.
          float base=smoothstep(-.01,.18,level+.044*grain);
          vec3 stipe=mix(vec3(.31,.231,.164),vec3(.676,.534,.377),base);
          stipe*=.84+.49*grain+.28*smoothness*(veins-.31);
          stipe+=vec3(.19,.157,.116)*smoothstep(.19,.48,level);
          float warm=.5+.29*seed+.19*habit.y;
          vec3 russet=mix(vec3(.607,.161,.047),vec3(.865,.311,.047),warm);
          float amber=smoothstep(.014,.92,height+.34*grain*crown-.09*seed);
          vec3 skinTone=mix(russet,vec3(.915,.465,.118),amber);
          skinTone=mix(skinTone,vec3(1.,.69,.351),edge*(.66+.16*veins*smoothness));
          float flecks=(skin1.a+.27*skin2.a)*crown;
          skinTone=mix(skinTone,vec3(.928,.77,.555),min(1.,flecks));
          skinTone*=1.+crown*(.55*grain+.175*edge*smoothness*(veins-.5));

          // The warm colour is the campaign cue. Concentrate emission at
          // exposed gill edges, with a softer transmitted band at the lip.
          vec3 flank=mix(vec3(.518,.183,.052),vec3(.98,.647,.305),layer.w);
          vec3 pigment=mix(mix(stipe,flank,gills),skinTone,cap);
          vec3 key=normalize(vec3(-.56,.68,.34));
          float light=max(0.,dot(n,key));
          float rim=pow(1.-clamp(dot(n,v),0.,1.),3.);
          vec3 direct=vec3(.28,.285,.329)+vec3(.568,.50,.441)*light;
          vec3 fire=vec3(1.,.488,.133);
          float inner=smoothstep(.037,.47,level)*(1.-cap)*(1.-gills);
          vec3 glow=fire*(gills*(.474+.61*layer.w)+.33*inner);
          glow+=mix(fire,vec3(1.,.31,.046),habit.y)*cap*
            (.111+.27*edge+.064*grain+.083*rim);
          float coat=pow(max(0.,dot(n,normalize(v+key))),62.);
          float shore=texture2D(lavaShore,world.xz/1024.).g*tileToWorld;
          vec3 under=lavaBounce(world,n,outward,pigment,shore);
          vec3 color=pigment*direct+glow;
          color+=under/(1.+under.r)+carpetGlow(cameraPosition-world,n,pigment)*.55;
          color+=caveDirect(world,n,outward,v,pigment,.36);
          color+=vec3(.23,.253,.29)*(rim*.59+coat*cap*(.93-.66*flecks));
          color*=.76+.24*base;
          gl_FragColor=vec4(mix(haze,color,caveTransmittance(length(cameraPosition-world)*density)),1.);
        }`,
    });
    this.mesh=new THREE.InstancedMesh(mushroomGeometry(),material,capacity);
    this.mesh.name='Cave mushrooms';
    this.mesh.frustumCulled=false;
    this.mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    this.mesh.visible=false;
    this.mesh.count=0;
    scene.add(this.mesh);
  }

  begin(palette:BiomePalette) {
    this.mesh.count=0;
    this.haze.value.setHex(palette.fogColor,THREE.LinearSRGBColorSpace);
    this.density.value=palette.fogDensity;
  }

  place(row:WorldSprite,base:THREE.Vector3,eye:THREE.Vector3,aspect:number) {
    if (!isLivingMushroom(row) || this.mesh.count>=capacity || base.distanceToSquared(eye)>96**2) return false;
    const height=row.height/64, width=height*aspect;
    this.matrix.makeRotationY(row.entity*2.399963);
    this.matrix.scale(this.scale.set(width,height,width)).setPosition(base);
    this.mesh.setMatrixAt(this.mesh.count++,this.matrix);
    return true;
  }

  finish() {
    this.mesh.visible=this.mesh.count>0;
    if (this.mesh.visible) this.mesh.instanceMatrix.needsUpdate=true;
  }

  dispose() {
    this.mesh.removeFromParent();
    this.mesh.geometry.dispose();
    this.mesh.material.dispose();
    this.skin.dispose();
    this.colonies.dispose();
    this.mesh.dispose();
  }
}
