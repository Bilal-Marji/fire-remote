// reads hex on stdin, applies the driver's own FixReportMap, prints "result hex"
#include <stdio.h>
#include "fixmap.h"
int main(int c,char**v_){ int route=c>1; (void)v_; unsigned char b[1024]; size_t n=0; unsigned v; while(n<sizeof b && scanf("%2x",&v)==1) b[n++]=(unsigned char)v;
 if(route){ n=RouteReport(b,n,n<4?n:sizeof b); printf("%d ",(int)n); } else printf("%d ",FixReportMap(b,n)); for(size_t i=0;i<n;i++) printf("%02x",b[i]); return 0; }
