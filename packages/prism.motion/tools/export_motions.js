// Turns the animation libraries (glb, CC0) into crate/library/motions.bin, on the bones of crate/src/bone.rs:
//   node tools/export_motions.js <three.min.js> <folder with ual1.glb and ual2.glb>
// A clip keeps, per frame and bone, how much the bone turned in the world since the T-pose; the package applies that to any body.
// File: u32 size of the header, header (JSON), then for every frame: 3 f32 hips offset + 1 f32 clearance of the lower foot
// (both in hip heights) and 27 quaternions of 4 i16.
const fs=require('fs'),path=require('path'),[three,SRC]=process.argv.slice(2).map(p=>path.resolve(p));
const T=require(three),THREE=T.Quaternion?T:globalThis.THREE;
const {Quaternion:Q,Vector3:V,Matrix4:M4}=THREE;
const side=s=>[[`arm${s}`,`upper_arm.${s}`,`upperarm`],[`fore${s}`,`forearm.${s}`,`lowerarm`],[`hand${s}`,`hand.${s}`,`hand`],[`fA${s}`,`f_middle.01.${s}`,`middle_01`],[`fB${s}`,`f_middle.02.${s}`,`middle_02`],[`thA${s}`,`thumb.01.${s}`,`thumb_01`],[`thB${s}`,`thumb.02.${s}`,`thumb_02`],[`leg${s}`,`thigh.${s}`,`thigh`],[`shin${s}`,`shin.${s}`,`calf`],[`foot${s}`,`foot.${s}`,`foot`],[`toe${s}`,`toe.${s}`,`ball`]].map(([a,b,c])=>[a,'DEF-'+b,`${c}_${s.toLowerCase()}`]);
const BONES=[['hips','DEF-hips','pelvis'],['spine','DEF-spine.001','spine_01'],['chest','DEF-spine.003','spine_03'],['neck','DEF-neck','neck_01'],['head','DEF-head','Head'],...side('L'),...side('R')];
// The libraries bend the back in three bones and lean a lot; seen from above that reads as a hunch. Our chest takes half of the
// middle one, and the trunk rises by these degrees (head and arms with it).
const UP=[[/^Sprint/,17],[/^Jog/,17],[/^Walk/,8],[/^Idle|^Sword_Idle/,8],[/./,5]];
// They also stand with the legs wide apart: standing clips bring them 45% closer.
const SKIP=/Pistol|_RM$|Driving|Phone|TPose|NinjaJump|Zombie_Scratch/,FPS=30;
// The clips that hit something, or let go of it: the mark is where a hand is fastest (a combo has one for every peak).
const HITS=/Attack|Regular_[ABC]$|Combo|Punch|Hook$|Throw|Shoot|OneShot|Chopping/;
function marks(name,loop,len,fs_,feet,hands){
  const nf=fs_.length,out=[];
  if(HITS.test(name)){
    const v=fs_.map((f,i)=>{const b=fs_[Math.min(i+1,nf-1)],a=fs_[Math.max(i-1,0)];return Math.max(...hands.map(h=>a.w[h].t.distanceTo(b.w[h].t)))}),top=Math.max(...v),gap=.25*nf/len,peaks=[];
    v.map((x,i)=>[x,i]).filter(p=>p[0]>top*(/Combo/.test(name)?.55:.999)).sort((a,b)=>b[0]-a[0]).forEach(([,i])=>{if(peaks.every(p=>Math.abs(p-i)>gap))peaks.push(i)});
    peaks.sort((a,b)=>a-b).forEach(i=>out.push(['Hit',+(i/nf).toFixed(3)]));
  }
  if(loop&&/^(Walk|Jog|Sprint|Crouch_Fwd|Zombie_Walk)/.test(name))[['StepLeft',feet[0]],['StepRight',feet[2]]].forEach(([mark,b])=>{
    const y=fs_.map(f=>f.w[b].t.y),low=Math.min(...y),edge=low+(Math.max(...y)-low)*.12,i=y.findIndex((v,i)=>v<=edge&&y[(i+nf-1)%nf]>edge);if(i>=0)out.push([mark,+(i/nf).toFixed(3)])});
  return out;
}
const clips=[],data=[];
[1,2].forEach(lib=>{
  const b=fs.readFileSync(path.join(SRC,`ual${lib}.glb`)),n=b.readUInt32LE(12),g=JSON.parse(b.subarray(20,20+n)),bin=b.subarray(28+n);
  const acc=i=>{const a=g.accessors[i],v=g.bufferViews[a.bufferView],k={SCALAR:1,VEC3:3,VEC4:4}[a.type];return new Float32Array(bin.buffer.slice(bin.byteOffset+(v.byteOffset||0)+(a.byteOffset||0)).slice(0,a.count*k*4))};
  const N=g.nodes,par=N.map(()=>-1);N.forEach((x,i)=>(x.children||[]).forEach(c=>par[c]=i));
  const rest=N.map(x=>({r:new Q(...(x.rotation||[0,0,0,1])),t:new V(...(x.translation||[0,0,0])),s:new V(...(x.scale||[1,1,1]))}));
  const world=loc=>{const w=[];const f=i=>w[i]||(w[i]=par[i]<0?{r:loc[i].r.clone(),t:loc[i].t.clone()}:(p=>({r:p.r.clone().multiply(loc[i].r),t:loc[i].t.clone().applyQuaternion(p.r).add(p.t)}))(f(par[i])));N.forEach((_,i)=>f(i));return w};
  const id=BONES.map(b=>{const i=N.findIndex(x=>x.name==b[lib]);if(i<0)throw'no bone '+b[lib];return i}),at=n=>id[BONES.findIndex(b=>b[0]==n)];
  const W0=world(rest),hip=W0[at('hips')].t.y;
  const dir=(a,b)=>W0[at(b)].t.clone().sub(W0[at(a)].t).normalize().toArray().map(x=>+x.toFixed(4));
  if(lib==1)module.exports.ref={armL:dir('armL','foreL'),foreL:dir('foreL','handL'),handL:dir('handL','fAL'),fAL:dir('fAL','fBL'),legL:dir('legL','shinL'),shinL:dir('shinL','footL'),armR:dir('armR','foreR'),foreR:dir('foreR','handR'),handR:dir('handR','fAR'),fAR:dir('fAR','fBR'),legR:dir('legR','shinR'),shinR:dir('shinR','footR')};
  const mid=N.findIndex(x=>x.name==['','DEF-spine.002','spine_02'][lib]);if(mid<0)throw'no middle spine';
  const feet=['footL','toeL','footR','toeR'].map(at);
  for(const a of g.animations){
    if(SKIP.test(a.name))continue;
    const ch=a.channels.map(c=>{const s=a.samplers[c.sampler];return{n:c.target.node,p:c.target.path,t:acc(s.input),v:acc(s.output)}}).filter(c=>c.p!='scale');
    const len=Math.max(...ch.map(c=>c.t[c.t.length-1])),loop=/_Loop|^Sword_Idle$/.test(a.name),nf=Math.max(2,Math.round(len*FPS)+(loop?0:1)),fs_=[];
    for(let f=0;f<nf;f++){
      const t=f/(loop?nf:nf-1)*len,loc=rest.map(x=>({r:x.r.clone(),t:x.t.clone()}));
      for(const c of ch){let i=0;while(i<c.t.length-2&&c.t[i+1]<t)i++;const k=c.t.length<2?0:Math.min(1,Math.max(0,(t-c.t[i])/(c.t[i+1]-c.t[i]))),j=Math.min(i+1,c.t.length-1);
        if(c.p=='rotation'){loc[c.n].r=new Q().fromArray(c.v,i*4).slerp(new Q().fromArray(c.v,j*4),k)}else loc[c.n].t=new V().fromArray(c.v,i*3).lerp(new V().fromArray(c.v,j*3),k)}
      const w=world(loc),h=w[id[0]].t.clone().sub(W0[id[0]].t).divideScalar(hip),cl=Math.min(...feet.map(i=>w[i].t.y-W0[i].t.y))/hip;
      fs_.push({w,h,cl});
      const turn=i=>w[i].r.clone().multiply(W0[i].r.clone().invert()).normalize(),up=UP.find(u=>u[0].test(a.name))[1],back=k=>new Q().setFromAxisAngle(new V(1,0,0),-up*k*Math.PI/180);
      data.push({h:[h.x,h.y,h.z,cl],q:id.map((i,b)=>{const n=BONES[b][0];if(n=='hips')return turn(i);if(/leg|shin|foot|toe/.test(n))return /^Idle/.test(a.name)?turn(i).slerp(new Q(),.45):turn(i);if(n=='spine')return back(.5).multiply(turn(i).slerp(turn(mid),.4));return back(1).multiply(n=='chest'?turn(i).slerp(turn(mid),.5):turn(i))})});
    }
    // metres (in hip heights) per second of the foot that is down: the speed at which nothing slides
    let sum=0,m=0;if(loop)for(let f=0;f<nf;f++){const u=fs_[f].w,v=fs_[(f+1)%nf].w;const i=feet[1],j=feet[3],k=u[i].t.y+v[i].t.y<u[j].t.y+v[j].t.y?i:j;sum+=(u[k].t.z-v[k].t.z)*nf/len;m++}
    clips.push({name:a.name,first:data.length-nf,frames:nf,length:+len.toFixed(4),looped:loop,speed:m?+(sum/m/hip).toFixed(3):0,marks:marks(a.name,loop,len,fs_,feet,[at('handL'),at('handR')])});
  }
});
const head=Buffer.from(JSON.stringify({bones:BONES.map(b=>b[0]),reference:module.exports.ref,clips}));
const out=Buffer.alloc(4+head.length+data.length*(16+BONES.length*8));let o=out.writeUInt32LE(head.length,0);o+=head.copy(out,o);
for(const d of data){for(const x of d.h)o=out.writeFloatLE(x,o);for(const q of d.q)for(const x of q.toArray())o=out.writeInt16LE(Math.round(Math.max(-1,Math.min(1,x))*32767),o)}
fs.writeFileSync(path.join(__dirname,'../crate/library/motions.bin'),out);
console.log(clips.map(c=>`${c.name} ${c.length}s ${c.speed||''} ${c.marks.join(' ')}`).join('\n'));
