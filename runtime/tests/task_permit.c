#include "fastc/task_permit.h"
#include <assert.h>
#include <stdio.h>

enum { N=16 };
static uint32_t rng=1234567;
static uint32_t next(void) {
    rng ^= rng<<13; rng ^= rng>>17; rng ^= rng<<5; return rng;
}
int main(void) {
    FcPermitBudget worker={3,0}, roots[2]={{2,0},{2,0}};
    FcPermit p[N]={0};
    int owner[N], parent[N], child[N];
    for(int i=0;i<N;++i) owner[i]=parent[i]=child[i]=-1;
    for(unsigned round=0;round<400000;++round) {
        int i=(int)(next()%N), j=(int)(next()%N), r=(int)(next()%2);
        size_t used[2]={0};
        for(int k=0;k<N;++k)
            if(owner[k]>=0 && parent[k]<0) ++used[owner[k]];
        switch(next()%3) {
        case 0: {
            FcAdmission expected=owner[i]>=0?FC_ADMIT_IMPOSSIBLE:
                used[r]>=2 || used[0]+used[1]>=3?FC_ADMIT_WAIT:FC_ADMIT_OK;
            assert(fc_permit_take(&roots[r],&worker,&p[i])==expected);
            if(expected==FC_ADMIT_OK) owner[i]=r;
            break;
        }
        case 1: {
            bool ok=owner[i]>=0 && child[i]<0 && owner[j]<0;
            assert(fc_permit_lend(&p[i],&p[j])==(ok?FC_ADMIT_OK:FC_ADMIT_IMPOSSIBLE));
            if(ok) { owner[j]=owner[i]; parent[j]=i; child[i]=j; }
            break;
        }
        default: {
            bool ok=owner[i]>=0 && child[i]<0;
            assert(fc_permit_return(&p[i])==ok);
            if(ok) {
                if(parent[i]>=0) child[parent[i]]=-1;
                owner[i]=parent[i]=-1;
            }
        }
        }
        used[0]=used[1]=0;
        for(int k=0;k<N;++k) {
            if(owner[k]<0) { assert(fc_permit_empty(&p[k])); continue; }
            assert(p[k].root==&roots[owner[k]] && p[k].worker==&worker);
            assert(p[k].parent==(parent[k]<0?NULL:&p[parent[k]]));
            assert(p[k].child==(child[k]<0?NULL:&p[child[k]]));
            if(parent[k]<0) ++used[owner[k]];
        }
        assert(roots[0].used==used[0] && roots[1].used==used[1]);
        assert(worker.used==used[0]+used[1] && worker.used<=3);
    }
    for(int pass=0;pass<N;++pass)
        for(int i=0;i<N;++i) if(p[i].root && !p[i].child) assert(fc_permit_return(&p[i]));
    assert(!worker.used && !roots[0].used && !roots[1].used);
    FcPermitBudget zero={0};
    assert(fc_permit_take(&zero,&worker,&p[0])==FC_ADMIT_IMPOSSIBLE);
    assert(fc_permit_take(&worker,&worker,&p[0])==FC_ADMIT_IMPOSSIBLE);
    puts("execution permits: 400000 differential operations and leaf-first drain passed");
}
