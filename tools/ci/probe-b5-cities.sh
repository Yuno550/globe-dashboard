#!/usr/bin/env bash
# Checks the building footprint sources added in round 6 (b5-cities) as they are
# served right now: one real 1 km square each, with exactly the addresses the
# app asks for (crates/server/src/footprints_world.rs), and the license each
# publisher's own catalogue states.
# - France: IGN BD TOPO "batiment" from the Géoplateforme WFS, central Paris
#   (Notre-Dame square). Licence: data.gouv.fr's record for BD TOPO (IGN).
# - Melbourne: City of Melbourne "2023 Building Footprints", the CBD square.
#   Licence: the dataset's own metadata on data.melbourne.vic.gov.au.
# - Boston: City of Boston "Boston Buildings with Roof Breaks", the City Hall
#   square. Licence: the dataset's record on Analyze Boston (data.boston.gov).
# - Edmonton: City of Edmonton "Rooflines (as of 2019)", downtown.
# Prints how many footprints came back, how many the app would stand up (the
# same height rules as the app), the tallest, and the license. Exits non-zero
# when a square answers but holds no usable buildings; an outside site that
# doesn't answer (time-out, 429, 5xx) is reported and skipped.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
fail=0

get() {
  # $1 label, $2 url -> $D/a, prints status; returns 1 when the outside site didn't answer properly
  rm -f "$D/a"
  info=$(curl -sSL -m 120 -A "$UA" -o "$D/a" -w "%{http_code} bytes %{size_download} type %{content_type} time %{time_total}s" "$2" 2>"$D/err")
  echo "$1: status $info $(head -c 200 "$D/err")"
  code=${info%% *}
  case "$code" in
    000 | 429 | 5??)
      echo "  SKIP $1: the outside site did not answer properly; not a failure"
      return 1
      ;;
  esac
  return 0
}

square() {
  # $1 label, $2 rule (fr, mel, bos, edm), $3 url
  get "$1" "$3" || return 0
  python3 - "$D/a" "$1" "$2" <<'PY' || fail=1
import json, sys
path, label, rule = sys.argv[1:4]
try:
    v = json.load(open(path))
except Exception as e:
    print(f'  {label}: not JSON ({e}):', open(path, 'rb').read(300))
    sys.exit(1)
feats = v.get('features') or []
def num(x):
    try:
        x = float(x)
        return x if x == x else None
    except (TypeError, ValueError):
        return None
def fr(p):
    if p.get('etat_de_l_objet') not in (None, 'En service'):
        return None
    g = num(p.get('altitude_minimale_sol')) or 0.0
    t = num(p.get('altitude_maximale_toit'))
    if t is not None and g + 0.5 < t < g + 400:
        return g, t
    h = num(p.get('hauteur'))
    return (g, g + h) if h is not None and 0.5 < h < 400 else None
def mel(p):
    if str(p.get('footprint_type', '')).lower() == 'bridge':
        return None
    t = num(p.get('footprint_max_elevation'))
    g = num(p.get('structure_min_elevation'))
    g = g if g is not None else num(p.get('footprint_min_elevation'))
    return (g, t) if t is not None and g is not None and 0.5 < t - g < 400 else None
def bos(p):
    st = str(p.get('Status') or '').lower()
    if any(w in st for w in ('demolish', 'propos', 'planned', 'removed')):
        return None
    g, r = num(p.get('Gnd_Elev_Ft')), num(p.get('Roof_Elev_Ft'))
    return (g * 0.3048, r * 0.3048) if g is not None and r is not None and 2 < r - g < 1500 else None
def edm(p):
    g, r = num(p.get('elevation_ground')), num(p.get('elevation_rooftop'))
    return (g, r) if g is not None and r is not None and 0.5 < r - g < 400 else None
f = {'fr': fr, 'mel': mel, 'bos': bos, 'edm': edm}[rule]
hs = [f(x.get('properties') or {}) for x in feats]
ok = [h for h in hs if h]
types = sorted({(x.get('geometry') or {}).get('type') for x in feats} - {None})
print(f'  {len(feats)} footprints, {len(ok)} stood up as blocks; geometry {types}')
if ok:
    tall = sorted(t - g for g, t in ok)
    print(f'  tallest {tall[-1]:.1f} m, median {tall[len(tall) // 2]:.1f} m')
if rule == 'bos':
    from collections import Counter
    print('  Status values:', dict(Counter(str((x.get('properties') or {}).get('Status')) for x in feats)))
if rule == 'edm':
    from collections import Counter
    print('  layer values:', dict(Counter(str((x.get('properties') or {}).get('layer')) for x in feats)))
if feats:
    # The smallest whole feature, printed in full (a real snippet for the unit tests).
    small = min(feats, key=lambda x: len(json.dumps(x.get('geometry'))))
    print('  smallest:', json.dumps(small, ensure_ascii=False, separators=(',', ':'))[:1500])
    # The largest outline, roughly in square metres, to catch a block or a whole site drawn as one building.
    import math
    def area(r):
        k = 111195.0
        c = math.cos(math.radians(r[0][1])) if r else 1
        return abs(sum((p[0] * q[1] - q[0] * p[1]) for p, q in zip(r, r[1:] + r[:1]))) / 2 * k * k * c
    def rings(g):
        t, c = (g or {}).get('type'), (g or {}).get('coordinates') or []
        return [p[0] for p in c if p] if t == 'MultiPolygon' else ([c[0]] if t == 'Polygon' and c else [])
    areas = sorted(area([q[:2] for q in r]) for x in feats for r in rings(x.get('geometry')) if len(r) > 2)
    if areas:
        print(f'  outline areas: largest {areas[-1]:.0f} m2, median {areas[len(areas) // 2]:.0f} m2, over 20000 m2: {sum(a > 20000 for a in areas)}')
if feats:
    print('  first:', json.dumps(feats[0].get('properties'), ensure_ascii=False)[:400])
    print('  first geometry:', json.dumps(feats[0].get('geometry'))[:300])
if 'exceededTransferLimit' in v or 'numberMatched' in v:
    print('  paging:', {k: v.get(k) for k in ('numberMatched', 'numberReturned', 'exceededTransferLimit') if k in v})
sys.exit(0 if ok else 1)
PY
}

square "Paris (IGN BD TOPO), square E1666214587" fr "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=BDTOPO_V3:batiment&outputFormat=application/json&srsName=EPSG:4326&BBOX=2.335500,48.848000,2.352000,48.860333,urn:ogc:def:crs:OGC:1.3:CRS84&PROPERTYNAME=cleabs,hauteur,altitude_minimale_sol,altitude_maximale_toit,etat_de_l_objet,date_creation,date_modification,geometrie&SORTBY=cleabs&COUNT=5000&STARTINDEX=0"
square "Melbourne CBD (City of Melbourne), square E0626225997" mel "https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints/exports/geojson?select=objectid,structure_id,footprint_type,footprint_max_elevation,structure_min_elevation,footprint_min_elevation,geo_shape&where=in_bbox(geo_point_2d,-37.818667,144.960500,-37.806333,144.977000)"
square "Boston City Hall (City of Boston), square E1588308715" bos "https://gis.bostonplans.org/hosting/rest/services/Boston_Building_Roofprints/FeatureServer/15/query?where=1%3D1&geometry=-71.064500,42.356333,-71.048000,42.368667&geometryType=esriGeometryEnvelope&inSR=4326&spatialRel=esriSpatialRelEnvelopeIntersects&outFields=OBJECTID,Gnd_Elev_Ft,Roof_Elev_Ft,Status&returnZ=false&outSR=4326&orderByFields=OBJECTID&resultOffset=0&resultRecordCount=2000&f=geojson"
EDM='https://data.edmonton.ca/resource/jpxi-a9a5.geojson?$select=the_geom,layer,elevation_ground,elevation_rooftop&$where=within_box(the_geom,53.552000,-113.502000,53.539667,-113.485500)&$order=:id&$limit=5000&$offset=0'
square "Downtown Edmonton (City of Edmonton), square E1722505320" edm "$EDM"

echo "--- BD TOPO dates and fields (the licence asks for the date of the data's last update)"
if get "BD TOPO batiment fields" "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=DescribeFeatureType&TYPENAMES=BDTOPO_V3:batiment&outputFormat=application/json"; then
  python3 -c "import json;v=json.load(open('$D/a'));print('  ', [p.get('name') for t in v.get('featureTypes',[]) for p in t.get('properties',[])])" || head -c 600 "$D/a"
fi
if get "Paris square, dates only" "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=BDTOPO_V3:batiment&outputFormat=application/json&srsName=EPSG:4326&BBOX=2.335500,48.848000,2.352000,48.860333,urn:ogc:def:crs:OGC:1.3:CRS84&PROPERTYNAME=cleabs,date_creation,date_modification,date_d_apparition,date_de_confirmation&SORTBY=cleabs&COUNT=5000&STARTINDEX=0"; then
  python3 -c "
import json
v=json.load(open('$D/a'))
f=[x.get('properties') or {} for x in v.get('features',[])]
for k in ('date_creation','date_modification','date_d_apparition','date_de_confirmation'):
    d=sorted(str(x.get(k)) for x in f if x.get(k))
    print('   ', k, len(d), 'set; newest', d[-1] if d else None, '| oldest', d[0] if d else None)
" || head -c 600 "$D/a"
fi
echo "--- licenses as each publisher's catalogue states them now"
if get "data.gouv.fr record for BD TOPO" "https://www.data.gouv.fr/api/1/datasets/bd-topo/"; then
  python3 -c "import json;v=json.load(open('$D/a'));print('  ', v.get('title'), '|', (v.get('organization') or {}).get('name'), '| license:', v.get('license'), '| last update:', v.get('last_update'))" || true
fi
if get "Melbourne dataset metadata" "https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints"; then
  python3 -c "import json;m=json.load(open('$D/a')).get('metas',{}).get('default',{});print('  ', m.get('title'), '| license:', m.get('license'), m.get('license_url'), '| modified:', m.get('modified'))" || true
fi
if get "Analyze Boston record" "https://data.boston.gov/api/3/action/package_show?id=boston-buildings-with-roof-breaks"; then
  python3 -c "import json;r=json.load(open('$D/a'))['result'];print('  ', r.get('title'), '| license:', r.get('license_title'), '| modified:', r.get('modified'));[print('   resource', x.get('format'), x.get('url')) for x in r.get('resources',[]) if 'FeatureServer' in (x.get('url') or '')]" || true
fi
if get "Edmonton dataset metadata" "https://data.edmonton.ca/api/views/jpxi-a9a5.json"; then
  python3 -c "import json;v=json.load(open('$D/a'));print('  ', v.get('name'), '| license:', json.dumps(v.get('license')), '| attribution:', v.get('attribution'))" || true
fi
echo "probe-b5-cities: $([ $fail = 0 ] && echo ok || echo FAILED)"
exit $fail
