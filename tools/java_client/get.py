"""Fetches a Java client of any version from Mojang (no sounds): get.py VERSION. Into $CLIENTS/VERSION (/tmp/java_clients)."""
import json,os,urllib.request,concurrent.futures as cf,hashlib,sys
V=sys.argv[1]; C=os.environ.get('CLIENTS','/tmp/java_clients'); R=C+'/'+V; A=C+'/assets'
def get(u,p,sha=None):
    if os.path.exists(p) and (not sha or hashlib.sha1(open(p,'rb').read()).hexdigest()==sha): return
    os.makedirs(os.path.dirname(p),exist_ok=True)
    for i in range(4):
        try:
            b=urllib.request.urlopen(u,timeout=60).read()
            if sha and hashlib.sha1(b).hexdigest()!=sha: raise Exception('sha')
            open(p,'wb').write(b); return
        except Exception as e: err=e
    raise Exception(u+' '+str(err))
m=json.load(urllib.request.urlopen('https://piston-meta.mojang.com/mc/game/version_manifest_v2.json'))
v=json.load(urllib.request.urlopen([x for x in m['versions'] if x['id']==V][0]['url']))
jobs=[(v['downloads']['client']['url'],R+'/client.jar',v['downloads']['client']['sha1'])]; cp=[R+'/client.jar']
for l in v['libraries']:
    ok=not l.get('rules') or any(r['action']=='allow' and r.get('os',{}).get('name','linux')=='linux' for r in l['rules'])
    a=l.get('downloads',{}).get('artifact')
    if ok and a and 'arm64' not in a['path'] and 'aarch' not in a['path']:
        jobs.append((a['url'],C+'/lib/'+a['path'],a['sha1'])); cp.append(C+'/lib/'+a['path'])
ix=v['assetIndex']; get(ix['url'],A+'/indexes/'+ix['id']+'.json',ix['sha1'])
for n,o in json.load(open(A+'/indexes/'+ix['id']+'.json'))['objects'].items():
    if n.endswith('.ogg'): continue
    h=o['hash']; jobs.append((f'https://resources.download.minecraft.net/{h[:2]}/{h}',f'{A}/objects/{h[:2]}/{h}',h))
with cf.ThreadPoolExecutor(24) as ex: list(ex.map(lambda j:get(*j),jobs))
open(R+'/cp','w').write(':'.join(cp)); open(R+'/index','w').write(ix['id']); print(V,len(jobs),v['mainClass'],v['javaVersion'],ix['id'])
