import re, sys
html = open(sys.argv[1], encoding="utf-8").read()
body = html.split("<body>", 1)[-1]
body = re.sub(r"</(li|h1|div|p|tr)>", " | ", body)
text = re.sub(r"<[^>]*>", " ", body)
print(re.sub(r"\s+", " ", text).replace(" | Retour |", "").strip()[:900])
