"""Build editor swatches from the pinned label and rating tables."""
import json
from pathlib import Path

def catalog():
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
                tint=base[0]
            if group=='ageRating':
                base=[age[int(key)][k] for k in ('background','border','color')]
                tint=base[0]
            if group=='rating':
                base=['rgba(0,0,0,0.8)',clear,dict(community='#ffc107',userReview='#e91e8c').get(key,white)]
                tint=dict(critic='#ff6b6b',userReview='#e91e8c').get(key,'#ffd166')
            accent=dict(community='#ffd166',critic='#ff8a8a',userReview='#ff8ac4',trending='#ffd166').get(key,white)
            swatches=dict(default=base,glass=['rgba(255,255,255,0.16)','rgba(255,255,255,0.35)',accent],
                outline=['rgba(0,0,0,0.35)',tint or 'rgba(255,255,255,0.6)',tint or white],
                dark=['rgba(0,0,0,0.82)',clear,accent],
                light=['rgba(255,255,255,0.92)',clear,dict(community='#b8860b',critic='#c62828',userReview='#ad1457').get(key,'#111111')],
                mono=['rgba(20,20,20,0.75)','rgba(255,255,255,0.2)','#e0e0e0'],
                poster=['#233349','#435b78',white])
            for preset,colors in swatches.items():
                palettes[preset][name]=dict(zip(['background','border','color'],colors))
    return dict(age=age,quality=[dict(label=k,**v) for k,v in quality.items()],presets=list(palettes),palettes=palettes,
                groups={g:[dict(key=k,name=v) for k,v in fields.items()] for g,fields in labels.items()})
