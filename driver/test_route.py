import subprocess
def r(h): p=subprocess.run(["./test_fix.exe","route"],input=h,capture_output=True,text=True).stdout.split(); return p[1] if len(p)>1 else ""
T=[("up","01 52 00 00","ef015200"),("back","01 f1 00 00","ef01f100"),("power","01 66 00 00","ef016600"),("key in 2nd slot","01 00 52 00","ef015200"),("release keys","01 00 00 00","ef000000"),
("vol up","02 e9 00 00 00","ef02e900"),("home","02 23 02 00 00","ef022302"),("release media","02 00 00 00 00","ef000000"),("app 1","ef a1 00 00","efa10000"),("battery","03 3a","033a"),("vendor f1","f1 01 02 03","f1010203"),("short","01 52","0152"),("one byte","02","02"),("empty","","")]
bad=[(n,r(a),b) for n,a,b in T if r(a)!=b]; print("routing:",len(T)-len(bad),"of",len(T),"correct",bad or "")
