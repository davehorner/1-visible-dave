"""Experimental T1 MRI skull segmentation, adapted from Dogdas et al. (2005).

Uses the existing ITKSkullStrip brain prior, not a fixed-distance cranial shell.
Outputs unvalidated MRI-derived skull candidates and orthogonal QA overlays.
Local dependencies: inspection/python-libs (ITK, NumPy, SciPy, scikit-image, Pillow).
"""
from pathlib import Path
import sys, json, time, hashlib, struct
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'inspection/python-libs'))
import numpy as np
from scipy import ndimage as ndi
from skimage.measure import marching_cubes
from PIL import Image, ImageDraw
import itk

OUT=ROOT/'inspection/mri-skull'; OUT.mkdir(exist_ok=True)
spacing=(1.5,1.,1.) # array Z,Y,X
start=time.monotonic()
v=np.load(ROOT/'inspection/volume.npy').astype(np.float32)
brain=np.load(ROOT/'inspection/itk-skullstrip/brain-mask-itk.npy').astype(bool)
assert v.shape==brain.shape==(124,256,256)
itk.MultiThreaderBase.SetGlobalDefaultNumberOfThreads(8)
image=itk.image_from_array(v);image.SetSpacing(spacing[::-1])
print('ITK edge-preserving denoising',flush=True)
f=itk.CurvatureAnisotropicDiffusionImageFilter.New(Input=image, NumberOfIterations=5,TimeStep=0.04,ConductanceParameter=3.)
f.Update(); smooth=itk.array_from_image(f.GetOutput())
np.save(OUT/'denoised.npy',smooth)

def largest(a):
 l,n=ndi.label(a)
 if n==0:return np.zeros_like(a,dtype=bool)
 sizes=np.bincount(l.ravel());sizes[0]=0
 return l==sizes.argmax()
def dilate(a,r):return ndi.distance_transform_edt(~a,sampling=spacing)<=r
def erode(a,r):return ndi.distance_transform_edt(a,sampling=spacing)>r
def close(a,r):return erode(dilate(a,r),r)
def opening(a,r):return dilate(erode(a,r),r)
def fill(a):
 # Cropped lateral FOV can leave 3-D cavities open; fill each sagittal slice too.
 a=ndi.binary_fill_holes(a)
 for z in range(a.shape[0]):a[z]=ndi.binary_fill_holes(a[z])
 return a
nonbrain=v[(~brain)&(v>0)]
base=float(nonbrain.mean());scalp_threshold=float(nonbrain[nonbrain>=base].mean())
print('Thresholds',base,scalp_threshold,flush=True)
head=largest(erode(fill(dilate(smooth>22.,2.)),2.))
head=fill(head)
# Large cubic opening removes ears/nose before selecting dark skull candidates.
modified=ndi.maximum_filter(ndi.minimum_filter(head,size=(17,25,25),mode='constant'),size=(17,25,25),mode='constant')
modified=erode(modified,2.)
print("head and modified scalp voxels",head.sum(),modified.sum(),flush=True)
np.save(OUT/"head.npy",head);np.save(OUT/"modified-scalp.npy",modified)
brain1=dilate(brain,1.);brain2=dilate(brain,2.)
reports=[]

def qa(name,mask):
 views=[('Sagittal 40',v[40],mask[40]),('Sagittal 62',v[62],mask[62]),('Sagittal 85',v[85],mask[85]),('Axial row 80',v[:,80,:],mask[:,80,:]),('Coronal col 110',v[:,:,110],mask[:,:,110]),('Coronal col 175',v[:,:,175],mask[:,:,175])]
 canvas=Image.new('RGB',(256*3,290*4),(18,22,30));draw=ImageDraw.Draw(canvas)
 for i,(title,g,m) in enumerate(views):
  gray=np.uint8(np.clip(g*255/176,0,255));rgb=np.repeat(gray[...,None],3,axis=2)
  x=(i%3)*256;y=(i//3)*580
  raw=Image.fromarray(rgb)
  if i>=3:raw=raw.resize((256,186))
  canvas.paste(raw,(x,y+24));draw.text((x+5,y+5),title+' | MRI',fill='white')
  overlay=rgb.copy();overlay[m]=(overlay[m]*0.35+np.array([245,180,30])*0.65).astype('uint8')
  overlay[m^ndi.binary_erosion(m)]=[0,230,255]
  annotated=Image.fromarray(overlay)
  if i>=3:annotated=annotated.resize((256,186))
  canvas.paste(annotated,(x,y+314));draw.text((x+5,y+295),title+' | skull candidate',fill='white')
 canvas.save(OUT/name)

for factor in (1.,0.75,1.25):
 t=base*factor;tag=f'{factor:.2f}'.replace('.','p')
 print('Segmenting threshold factor',factor,flush=True)
 dark=smooth<=t
 outer=largest((dark|brain2)&modified)
 outer=fill(close(outer,4.))&modified
 outer|=brain1
 bright=(smooth>t)&erode(outer,1.)
 inner=opening(bright|brain1,4.)|erode(outer,4.)|brain1
 inner&=outer
 skull=outer&~inner
 np.save(OUT/f'skull-candidate-{tag}.npy',skull)
 np.save(OUT/f'outer-{tag}.npy',outer)
 np.save(OUT/f'inner-{tag}.npy',inner)
 qa(f'qa-{tag}.png',skull)
 labels,n=ndi.label(skull);sizes=np.bincount(labels.ravel());sizes[0]=0
 evidence=skull&dark
 row={'factor':factor,'threshold':t,'volume_ml':float(skull.sum()*1.5/1000),'voxels':int(skull.sum()),'components':int(n),'largest_component_fraction':float(sizes.max()/max(1,skull.sum())),'dark_intensity_support_fraction':float(evidence.sum()/max(1,skull.sum())),'brain_overlap_voxels':int((skull&brain).sum()),'outside_scalp_voxels':int((skull&~head).sum())}
 reports.append(row);print(json.dumps(row),flush=True)
 if factor==1. and skull.any():
  # Keep all boundaries, including inner and outer skull surfaces and disconnected candidates.
  verts,faces,_,_=marching_cubes(np.pad(skull.astype('float32'),1),.5,spacing=spacing,allow_degenerate=False)
  verts-=np.array(spacing)
  # Native DICOM direction: patient = (-slice_mm, column_mm, -row_mm).
  patient=np.column_stack((-verts[:,0],verts[:,2],-verts[:,1]))
  lo=patient.min(0);hi=patient.max(0);patient-=np.array([(lo[0]+hi[0])/2,(lo[1]+hi[1])/2,lo[2]])
  triangles=patient[faces];normal=np.cross(triangles[:,1]-triangles[:,0],triangles[:,2]-triangles[:,0]);normal/=np.linalg.norm(normal,axis=1)[:,None]
  records=np.zeros(len(faces),dtype=[('normal','<f4',(3,)),('vertices','<f4',(3,3)),('attribute','<u2')]);records['normal']=normal;records['vertices']=triangles
  output=ROOT/'exports/skull-mri-experimental-life-size-mm.stl';output.parent.mkdir(exist_ok=True)
  output.write_bytes(b'EXPERIMENTAL MRI skull candidate; NOT validated; millimeters'.ljust(80,b' ')+struct.pack('<I',len(faces))+records.tobytes())
  row.update({'stl':str(output),'triangles':len(faces),'dimensions_mm':(hi-lo).tolist(),'stl_sha256':hashlib.sha256(output.read_bytes()).hexdigest()})
  # Mask with original patient geometry, directly reusable by ITK viewers.
  out_image=itk.image_from_array(skull.astype('uint8'));out_image.SetSpacing((1.,1.,1.5));out_image.SetDirection(itk.matrix_from_array(np.array([[0.,0.,-1.],[1.,0.,0.],[0.,-1.,0.]])))
  itk.imwrite(out_image,str(OUT/'skull-mri-candidate.nii.gz'),compression=True)
base_mask=np.load(OUT/'skull-candidate-1p00.npy')
for run in reports:
 tag=f"{run['factor']:.2f}".replace('.','p')
 other=np.load(OUT/f'skull-candidate-{tag}.npy')
 run['dice_with_base_candidate']=float(2*(base_mask&other).sum()/max(1,base_mask.sum()+other.sum()))
qa_image=Image.open(OUT/'qa-1p00.png')
overview=Image.new('RGB',(768,560),(18,22,30))
for k,(x,y) in enumerate([(256,0),(0,580),(512,580)]):
 overview.paste(qa_image.crop((x,y,x+256,y+280)),(k*256,0))
 overview.paste(qa_image.crop((x,y+290,x+256,y+570)),(k*256,280))
overview.save(OUT/'qa-overview.png')
report={'algorithm':'Experimental adaptation of Dogdas et al. 2005, not BrainSuite implementation','reference':'https://pmc.ncbi.nlm.nih.gov/articles/PMC6871678/','brain_prior':'Existing ITKSkullStrip native brain mask','preprocessing':'ITK curvature anisotropic diffusion, 5 iterations','adaptations':['Physical sphere morphology in mm','Large scalp opening uses anisotropic 25x25x17 box','Sagittal hole filling for cropped lateral FOV','Maximum thickness constraint 4 mm; can underestimate thicker bone','Scalp threshold lowered to 22: empirical threshold 73 excluded too much scalp on this image'],'shape_zyx':list(v.shape),'spacing_xyz_mm':[1.,1.,1.5],'thresholds':{'skull':base,'scalp_empirical':scalp_threshold,'scalp_used':22.},'runs':reports,'validation':'No CT or manual bone reference. MRI-derived candidates, not verified anatomical skull. Skull base, sinuses, marrow and thin bone can be misclassified.','elapsed_seconds':time.monotonic()-start}
report['inputs']={str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in [ROOT/'inspection/volume.npy',ROOT/'inspection/itk-skullstrip/brain-mask-itk.npy']}
report['inspection_findings']=['Cranial-vault outline is partly recovered from MRI intensities.','False positives remain at sinuses, skull base and neck.','Threshold sensitivity is substantial; not suitable to replace the viewer skull layer or claim a print-ready anatomical skull.']
(OUT/'report.json').write_text(json.dumps(report,indent=2),encoding='utf-8')
print('Finished',report['elapsed_seconds'],flush=True)
