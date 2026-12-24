"""Build editor swatches from the pinned label and rating tables."""
import json
from pathlib import Path

def luminance(color):
    if color=='red': color='#ff0000'
    def linear(n):
        v=int(n,16)/255
        return v/12.92 if v<=0.04045 else ((v+0.055)/1.055)**2.4
    return sum(w*linear(color[i:i+2]) for i,w in [(1,.2126),(3,.7152),(5,.0722)])

def catalog(categories):
    read=lambda name:json.loads(Path(name).read_text())
    labels=read('port/labels.json')
    tags=Path('upstream/js/tags')
    vocab=read(tags/'status-vocabulary.json')
    en=read('upstream/js/locales/en.json')
    genre=read(tags/'genre-icons.json')
    labels['genre']={**genre['labels'],'other':'Other'}
    labels['status']={x['style']:en.get(x['label'],x['style']).replace('#{rank} Today','Trending') for x in vocab['badges'].values() if 'style' in x}
    labels['language']=dict(flag='Flag image',code='Language codes',subtitles='Subtitles',countBadge='Dual / Multi',dual='Dual',multi='Multi')
    labels['custom']={}
    source=Path('upstream/Assets/PosterTags')
    quality=read(source/'quality-colours.json')['labels']
    labels['quality']={k:k for k in quality}
    ratings=read(source/'age-rating-colours.json')
    age=[]
    for i,row in enumerate(ratings['styles']):
        values=[k for k,v in ratings['ratings'].items() if v==i]
        sample=next((k for k in ['G','PG','PG-13','R','NC-17','NR','R18+','AU-M','16','TV-MA'] if k in values),next(iter(values),str(i)))
        age.append(dict(id=str(i),sample=sample,ratings=values,background=row.get('background-color','#607D8B'),border=row.get('border-color','rgba(255,255,255,0.25)'),color=row.get('color','#ffffff')))
    labels['ageRating']={r['id']:r['sample'] for r in age}
    palettes={k:{} for k in ['default','glass','outline','dark','light','mono','poster']}
    for group,entries in labels.items():
        for key in entries or ['*']:
            name=group+':'+key
            white='#ffffff'
            clear='rgba(0,0,0,0)'
            tint=None
            base=['rgba(15,15,15,0.72)','rgba(255,255,255,0.18)',white]
            if group=='quality':
                base=[quality[key]['background'],'rgba(255,255,255,0.15)',quality[key]['color']]
                category=categories.get(key)
                tint={'resolution':'#1e88e5','dynamicRange':'#ef6c00','specialFormat':'#ef6c00','audioInfo':'#2e7d32'}.get(category,'#546e7a')
            elif group=='ageRating':
                base=[age[int(key)][k] for k in ('background','border','color')]
                tint=base[1] if luminance(base[0])<0.03 else base[0]
            elif group=='rating':
                base=['rgba(0,0,0,0.85)' if key=='community' else 'rgba(0,0,0,0.8)',clear,dict(community='#ffc107',userReview='#e91e8c').get(key,white)]
                tint=dict(critic='#ff6b6b',userReview='#e91e8c').get(key,'#ffd166')
            elif group=='genre': base=['rgba(10,10,10,0.8)','rgba(255,255,255,0.2)','#e0e0e0']
            elif group=='custom': base=['rgba(38,50,56,0.88)','rgba(255,255,255,0.22)',white]
            elif group=='awards': base=['rgba(15,15,15,0.85)',clear,white]
            elif group=='logos':
                base={'company':['rgba(255,255,255,0.9)','rgba(0,0,0,0.12)','#111111'],
                      'text':['rgba(0,0,0,0.75)','rgba(255,255,255,0.25)',white]}.get(key,['rgba(0,0,0,0.6)','rgba(255,255,255,0.2)',white])
            accent=white
            light='#111111'
            if group=='rating':
                accent=dict(community='#ffd166',critic='#ff8a8a',userReview='#ff8ac4').get(key,white)
                light=dict(community='#b8860b',critic='#c62828',userReview='#ad1457').get(key,light)
            if group=='status' and key=='trending': accent='#ffd166'
            if group=='ageRating': light=tint
            swatches=dict(default=base,glass=['rgba(255,255,255,0.16)','rgba(255,255,255,0.35)',accent],
                outline=['rgba(0,0,0,0.35)',tint or 'rgba(255,255,255,0.6)',tint or white],
                dark=['rgba(0,0,0,0.82)',clear,accent],
                light=['rgba(255,255,255,0.92)',clear,light],
                mono=['rgba(20,20,20,0.75)','rgba(255,255,255,0.2)','#e0e0e0'],
                poster=['#b22222','#da4b4b',white])
            if group=='language' and key=='flag':
                for preset,colors in swatches.items():
                    swatches[preset]=[clear,colors[1] if preset in ('glass','outline','mono') else clear,white]
            for preset,colors in swatches.items():
                palettes[preset][name]=dict(zip(['background','border','color'],colors))
    return dict(age=age,quality=[dict(label=k,**v) for k,v in quality.items()],presets=list(palettes),palettes=palettes,
                groups={g:[dict(key=k,name=v) for k,v in fields.items()] for g,fields in labels.items()})
