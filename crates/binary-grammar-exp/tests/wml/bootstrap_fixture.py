"""Generate a WML v0 fixture from readable expression notation.
Only a test-fixture authoring aid; no Python at execution time.
Run from this directory: python3 bootstrap_fixture.py > bootstrap.wml
"""
nodes = set("op x y z target body quote arg choose eq field pair head tail call fail yes no unit red blue evaluate identity loop f_test f_bad f_lazy f_loop f_pair f_field f_arg".split())
facts = []
def expr(op, **fields):
    name = "e" + str(len(nodes))
    nodes.add(name)
    facts.append((name, "op", op))
    facts.extend((name, k, v) for k,v in fields.items())
    return name
Q=lambda x:expr("quote",x=x)
A=lambda:expr("arg")
I=lambda c,t,f:expr("choose",x=c,y=t,z=f)
E=lambda a,b:expr("eq",x=a,y=b)
G=lambda a,b:expr("field",x=a,y=b)
P=lambda a,b:expr("pair",x=a,y=b)
H=lambda a:expr("head",x=a)
T=lambda a:expr("tail",x=a)
C=lambda f,a:expr("call",target=f,x=a)
F=lambda:expr("fail")
# The evaluator is written using exactly the same expression vocabulary
# it interprets. Its argument is pair(expression node, guest environment).
e = H(A())
env = T(A())
read = lambda k:G(e,Q(k))
ev = lambda sub:C("evaluate",P(sub,env))
x,y,z = [ev(read(k)) for k in ("x","y","z")]
cases = [
    ("quote", read("x")),
    ("arg", env),
    ("choose", I(x,y,z)),
    ("eq", E(x,y)),
    ("field", G(x,y)),
    ("pair", P(x,y)),
    ("head", H(x)),
    ("tail", T(x)),
    ("call", C("evaluate",P(G(read("target"),Q("body")),x))),
    ("fail", F()),
]
root=F()
for op,result in reversed(cases):
    root=I(E(read("op"),Q(op)),result,root)
facts.append(("evaluate","body",root))
facts.append(("identity","body",A()))
facts.append(("loop","body",C("loop",A())))
facts.append(("f_test","body",I(E(C("identity",Q("red")),Q("red")),Q("blue"),F())))
facts.append(("f_bad","body",F()))
facts.append(("f_lazy","body",I(Q("yes"),Q("red"),F())))
facts.append(("f_loop","body",C("loop",Q("unit"))))
facts.append(("f_pair","body",H(P(Q("blue"),Q("red")))))
facts.append(("f_field","body",G(Q("identity"),Q("body"))))
facts.append(("f_arg","body",A()))
print("wml 0")
for name in sorted(nodes): print(f'node {name} label "{name}"')
for i,(a,b,c) in enumerate(facts): print(f"fact r{i}: {a} {b} {c}")
