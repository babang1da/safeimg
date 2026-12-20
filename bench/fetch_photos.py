#!/usr/bin/env python3
"""Download a small set of public-domain/CC photos from Wikimedia Commons (featured pictures, 2400 px thumbnails) for the benchmark.
usage: fetch_photos.py OUT_DIR   (polite: 1.5 s between requests; Wikimedia may rate-limit, re-run to get more)"""
import json,urllib.request,urllib.parse,os,time,sys
UA='safeimg-bench-corpus-fetch/0.1 (small research batch)'
def api(**p):
    p['format']='json'
    u='https://commons.wikimedia.org/w/api.php?'+urllib.parse.urlencode(p)
    return json.load(urllib.request.urlopen(urllib.request.Request(u,headers={'User-Agent':UA}),timeout=60))
cats=['Category:Featured pictures of landscapes','Category:Featured pictures of animals','Category:Featured pictures of architecture','Category:Featured pictures of people','Category:Featured pictures of plants','Category:Featured pictures of food']
out=sys.argv[1]; n=0
for c in cats:
    r=api(action='query',generator='categorymembers',gcmtitle=c,gcmtype='file',gcmlimit=14,prop='imageinfo',iiprop='url|mime|size',iiurlwidth=2400)
    for pg in r.get('query',{}).get('pages',{}).values():
        ii=pg['imageinfo'][0]
        if ii['mime']!='image/jpeg': continue
        u=ii.get('thumburl') or ii['url']
        fn=os.path.join(out,'wc%03d.jpg'%n)
        try:
            req=urllib.request.Request(u,headers={'User-Agent':UA})
            data=urllib.request.urlopen(req,timeout=120).read()
            if data[:2]==b'\xff\xd8': open(fn,'wb').write(data); n+=1
        except Exception as e: print('fail',u,e,file=sys.stderr)
        time.sleep(1.5)
print('got',n)
