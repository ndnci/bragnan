import json, sys
subjects = json.load(open(sys.argv[1]))
print(json.dumps({s: "archive" for s in subjects}))
