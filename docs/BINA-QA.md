# From A+B to a binary network: twenty questions with Beibei

[简体中文](BINA-QA.zh-CN.md)

**Co-author and design contributor: Beibei, the Bina initiator's nephew, a ninth-grade student and competitive-programming (OI) enthusiast.**

In the early hours of December 25, 2026, Beibei began with basic programming-contest tasks and questioned Dot about Bina. This edited Q&A preserves the order and substance of the questions, combines related follow-ups, omits unrelated material, and updates answers in light of subsequent discussion and tested development candidates. It is not a verbatim transcript. The examples and test results describe an independent development candidate, not a claim that all features are shipped in the current public preview.

**How to read the code:** “Public preview” examples use syntax already present in the public repository. “Development candidate” examples correspond to the independent candidate; some need `bina run-collections` or another specialized execution path, and are not promises about GitHub main. “Design sketch” means explanatory notation, not compilable source. Outputs, complexity and limitations refer to the displayed program.

## 1. What are Bina's distinctive features?

**Answer:** Bina is a programming language built around binary relations, aiming to unify programs, data, types, events and persistence. Stable node identities and unlabeled directed binary links form its foundation; text, indexes and physical layouts are derived representations. It targets relationship-rich applications and aims to reduce repetitive object, ORM and database mappings.

**Design sketch (not source code):** The same entity can participate in multiple relations without losing its identity.

```text
Product:42 ──→ Stock:7
Stock:7 ──→ Available
Order:9 ──→ Product:42
```

## 2. Can you give examples?

**Answer:** Consider a shop: stock units relate to products, orders relate to products and requests. Reserving stock and creating an order must succeed or roll back together. A unified relation model does not eliminate the need for business rules.

**Design sketch:** A unit already reserved by an order must not be allocated again. Commit both writes together, rather than assuming two independent commands form a transaction.

```text
read Stock:7 → Available
validate request
atomic commit: Stock:7 → Reserved; Order:9 → Stock:7
on failure: neither write persists
```

## 3. Explain it so even a second grader can understand, comparing C++ and JS.

**Answer:** Think of things as building blocks and their relationships as strings linking them. Typical C++ and JavaScript applications choose storage and map program objects to persistent data; Bina aims to express and manage these relationships directly. C++ excels at low-level control, JavaScript at web development. Bina must demonstrate that its relation-native approach saves work, not that other languages cannot solve the problem.

**A tiny example:** All three languages can add 3 and 5. The difference is not arithmetic, but Bina’s aim to keep program and data relationships in one semantic network.

```cpp
int sum = 3 + 5;
```

```javascript
const sum = 3 + 5;
```

```bina
fn main()->Int { 3+5 }
```

Bina: public preview; returns 8.

## 4. Go deeper with real examples; compare how the three languages solve them.

**Answer:** For the shop, a typical C++/JS plus SQLite solution defines products and stock, tables, queries and transactions; good libraries or ORMs reduce the code. Bina's development sample expresses stock ownership and order status as relations, queries them within an authorized scope, and commits stock updates and order creation atomically. A working sample is not proof of superior production-scale performance.

**Concrete task:** Five items in stock, buy three, output two remaining; invalid or excessive quantity returns -1. The three versions express the same pure rule; none claims to persist an order.

**C++ (standalone)**

```cpp
#include <iostream>
int main() {
    int stock = 5, quantity = 3;
    std::cout << (quantity > 0 && stock >= quantity
        ? stock - quantity : -1) << '\n';
}
```

**JavaScript**

```javascript
const stock = 5, quantity = 3;
console.log(quantity > 0 && stock >= quantity
    ? stock - quantity : -1);
```

**Bina (public preview)**

```bina
fn remaining_stock(quantity:Int,stock:Int)->Int {
    if quantity>0 && stock>=quantity { stock-quantity } else { 0-1 }
}
fn main()->Int { remaining_stock(3,5) }
```

The public [order rules](../examples/order-system/order.bina) also define pricing, payment and cancellation. The relationship-native shop candidate operates on products, stock and orders within an authorized transaction. Below is the candidate’s core program with reference imports; it needs the shop declaration, authorized store and inputs, not a zero-argument standalone script. Results: 0=no stock, 1=success, 2=repeated request, 3=conflict.

```bina
import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import refs.count(field:Ref,value:Ref)->Int;
import refs.select(field:Ref,value:Ref,ordinal:Int)->Ref;
import refs.find(field:Ref,value:Ref)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
import refs.create(f1:Bytes,v1:Ref,f2:Bytes,v2:Ref,f3:Bytes,v3:Ref,f4:Bytes,v4:Ref)->Ref;

fn main()->Int {
    let product:Ref=refs.input(1);
    let request:Ref=refs.input(2);
    let request_field:Ref=refs.named("request");
    if refs.count(request_field,request)>0 {
        let previous:Ref=refs.find(request_field,request);
        if refs.get(previous,"order-product")==product { 2 } else { 3 }
    } else {
        let field:Ref=refs.named("stock-product");
        let available:Ref=refs.named("available");
        let n:Int=refs.count(field,product);
        let i:Int=while k:Int=0;if k<n {
            refs.get(refs.select(field,product,k),"stock-status")!=available
        } else { false } { k+1 };
        if i==n { 0 } else {
            let unit:Ref=refs.select(field,product,i);
            let ok:Bool=refs.set(unit,"stock-status",refs.named("reserved"));
            if ok {
                let order:Ref=refs.create("order-product",product,"unit",unit,"request",request,"order-status",refs.named("open"));
                1
            } else { 0 }
        }
    }
}
```

Verified against the candidate shop (requires the candidate’s full example directory; do not run against an existing production store):

```sh
D=mall-qa-store
bina app examples/order-system/mall.bapp "$D" init
bina app examples/order-system/mall.bapp "$D" stock tea
bina app examples/order-system/mall.bapp "$D" reserve tea req-a
bina app examples/order-system/mall.bapp "$D" reserve tea req-a
bina app examples/order-system/mall.bapp "$D" orders
bina app examples/order-system/mall.bapp "$D" stock tea
```

Observed: initialized, stock 2, created, repeat request creates nothing, orders 1, stock 1. C++ and JS can also enforce these guarantees with database transactions. Bina explores keeping entity identity, relations, business rules and transactional storage together, avoiding repeated ORM mappings. This demonstrates the representation, not a performance benchmark across languages.

## 5. How can a language only expressing relations be general-purpose, or even Turing-complete?

**Answer:** Static relations alone are insufficient: execution rules are necessary. A chain can represent a nonnegative integer; increment, decrement, zero-testing, conditional branching and repetition suggest a two-counter machine. With unbounded theoretical resources that model is Turing-complete. This explains feasibility, not a completed formal proof for Bina; real executions are bounded.

**Design sketch:** The number 3 can be represented as a three-link chain; removing its last link represents decrement. This public preview example repeatedly decrements and returns 0; it is not a complete two-counter machine.

```text
zero → one → two → three
dec(three) → two
zero?(zero) → true
```

```bina
fn main()->Int {
    while n:Int=3; n>0 { n-1 }
}
```

## 6. Graph theory? It looks similar.

**Answer:** Yes, graphs are a good way to understand it. Graph theory studies structure, graph databases store and query it, and Bina also aims to execute and change a relation network using rules. Named edges in a diagram are explanatory notation, not the primitive unlabeled directed links.

**Design sketch (not Bina syntax):** The program cares that an inventory relation changes; the original node keeps its identity.

```text
before: StockUnit → Available
after:  StockUnit → Reserved
        Order → StockUnit
```

## 7. Write an A+B problem in Bina. No need to run it; just explain how it works.

**Answer:** A function returns a+b, and calling add(3,5) from main gives 8. Parameters, expressions and calls can be represented by relations without manually drawing edges. The function form is already present in the public repository; a later candidate also contains a standard-input/output example.

```bina
fn add(a:Int,b:Int)->Int { a+b }
fn main()->Int { add(3,5) }
```

The function form above corresponds to public [functions.bina](../examples/binary-programming/functions.bina). For ordinary contest stdin/stdout, here is an actual **development candidate** program that reads two integers and emits the sum and newline.

```bina
import io.read_int()->Int;
import io.write(data:Bytes)->Int;

fn main()->Int {
    let a:Int=io.read_int();
    let b:Int=io.read_int();
    io.write(byte_push(int.format(a+b),10))
}
```

With the candidate, save as add.bina and run:

```sh
bina store-file add.bina add.bnet
bina package-compile-ir add.bnet add.bpk
printf '3 5\n' | bina run-stdio add.bpk
```

Output: 8. Requires the candidate’s standard I/O capability.

## 8. Write a simple branch to distinguish uppercase and lowercase letters. Ignore I/O.

**Answer:** Here the input is an ASCII integer; 1 denotes uppercase, 2 lowercase and 0 other characters. Execution selects one of two branches based on the current value.

```bina
fn classify(c:Int)->Int {
    if c<65 {0} else {
        if c<91 {1} else {
            if c<97 {0} else {
                if c<123 {2} else {0}
            }
        }
    }
}
fn main()->Int { classify(97) }
```

For example, classify(65) returns 1, classify(97) returns 2, and classify(48) returns 0. This is ASCII classification, not full Unicode letter classification.

## 9. For loops, write a straightforward O(√n) primality test.

**Answer:** Try divisors starting from 2. candidate<=n/candidate avoids multiplication overflow. Stop on a divisor; otherwise passing the square root means prime. The conversation exposed missing division and remainder; the later development candidate implements and tests them. This function is from its tested example.

```bina
fn is_prime(n:Int)->Bool {
    if n<2 {false} else {
        let d:Int=while (candidate:Int=2;
            candidate<=n/candidate && n%candidate!=0) {
            next: candidate+1
        };
        d>n/d
    }
}
```

Add this main immediately after is_prime to make a complete candidate program. 97 and 2 are prime; 91 and 1 are not.

```bina
fn main()->Bool {
    is_prime(97) && is_prime(2) &&
    is_prime(91)==false && is_prime(1)==false
}
```

Expected: true. Worst-case O(√n) trial divisions and O(1) auxiliary algorithmic space, excluding interpreter overhead.

## 10. Wait, where is the loop? Why can a loop be assigned to a variable?

**Answer:** The while expression starts with d=2, checks d<5 and uses next to produce the new state. It visits 2, 3, 4, 5 and returns 5. The variable receives the result, not the loop itself.

```bina
let x:Int=while (d:Int=2; d<5) {
    next: d+1
};
```

Complete development-candidate program, result 5.

```bina
fn main()->Int {
    let x:Int=while (d:Int=2; d<5) { next: d+1 };
    x
}
```

## 11. That doesn't seem intuitive. I cannot see the loop body.

**Answer:** A fair criticism. The old form made the next state implicit in the body result. The later candidate uses parentheses and explicit next:, retaining compatibility. Neither humans nor AI should pay extra effort to understand everyday loops.

Compare: **public preview, old form** (the body value is the next state, result 5).

```bina
fn main()->Int {
    while d:Int=2; d<5 { d+1 }
}
```

**Development candidate, newer form** (explicit next, same result 5).

```bina
fn main()->Int {
    while (d:Int=2; d<5) { next: d+1 }
}
```

## 12. Write a simple bracket-matching algorithm; ([)] should fail. It is a stack problem.

**Answer:** A stack is last-in, first-out. Push opening brackets. On closing brackets, fail if empty; otherwise pop and check the pair. At the end the stack must be empty. ([)] fails when ) meets [ at the top. A stack can be expressed using previous links; the candidate uses a local Vec for O(n) scanning and O(n) worst-case auxiliary space. This local container is not yet a dynamically evolved network structure.

Here is the actual **development candidate** stack implementation. Its main covers valid nesting, an empty string, non-bracket characters, crossed pairs, lone closing and unclosed opening brackets. Run `bina run-collections brackets.bina`; expected true.

```bina
import vec.new()->Ref;
import vec.len(v:Ref)->Int;
import vec.push(v:Ref,value:Int)->Bool;
import vec.pop(v:Ref)->Int;

fn balanced(text:Bytes)->Bool {
    let stack:Ref=vec.new();
    let end:Int=byte_len(text);
    let pos:Int=while (i:Int=0; i>=0 && i<end) {
        next: let c:Int=byte_at(text,i);
        if c==40 || c==91 || c==123 {
            let ok:Bool=vec.push(stack,c);
            if ok {i+1} else {0-1}
        } else {
            if c==41 || c==93 || c==125 {
                if vec.len(stack)==0 {0-1} else {
                    let opening:Int=vec.pop(stack);
                    if (opening==40 && c==41) || (opening==91 && c==93) || (opening==123 && c==125) {i+1} else {0-1}
                }
            } else {i+1}
        }
    };
    pos==end && vec.len(stack)==0
}
fn main()->Bool {
    balanced("([{}])") && balanced("") && balanced("a(b[c])") &&
    balanced("([)]")==false && balanced(")")==false && balanced("(((")==false && balanced("{]")==false
}
```

## 13. I cannot understand a word. Add comments explaining how it works.

**Answer:** This was an important reminder: the original answer made readers manually link a simple stack. Reading ( pushes it; reading [ pushes a second element; reading ) checks the last element [, so it fails. Ordinary code should express push/pop directly and explain its state transitions and edge cases, rather than requiring readers to reconstruct the underlying graph.

Step-by-step comments on the real code above (**algorithm sketch, not Bina source**):

```text
stack = []                       # empty stack
for each character c:
    if c opens: push(c)          # remember unmatched opening bracket
    else if c closes:
        if stack is empty: return false
        opening = pop()          # most recent opening bracket
        if not a pair: return false
return stack is empty            # no unmatched openings
```

The real candidate uses ASCII pairs 40/41, 91/93, 123/125; i=-1 is an error-exit marker, not an array index.

## 14. If a linked list is a graph, is that the only data structure? How do we get O(1) point reads/writes and O(N) range operations and insert/delete?

**Answer:** A common relation semantics does not require physical edge traversal for everything. A dynamic array with contiguous fixed-width slots offers O(1) indexed reads/writes; touching k elements costs O(k); middle insert/delete costs O(N) in the worst case. Appending is typically amortized O(1). An efficient layout and its operations must preserve identity, relations and behavior.

**Development candidate:** Fixed-array point update and lookup (result 7).

```bina
fn main()->Int {
    let a=array.new(4,0);
    let changed:Bool=array.set(a,1,7);
    array.get(a,1)
}
```

Middle insertion/removal requires shifting elements in a dynamic array. **Algorithm sketch**, not a claim that general insert/erase APIs are shipped.

```text
[10, 20, 30] sum(0..2) → 30
[10, 20, 30] add(1..3, 5) → [10, 25, 35]
[10, 20, 30] insert(1, 99) → [10, 99, 20, 30]
[10, 99, 20, 30] erase(1) → [10, 20, 30]
get(1) → 20
```

Ranges here are half-open: sum(0..2) reads two positions, and add(1..3,5) modifies two positions.

## 15. Is it silly to manually build a graph for every data structure? Should we implement common structures like STL?

**Answer:** Yes. Common arrays, lists, maps, sets and queues belong in reusable libraries, not hand-built graphs. The initial answer proposed reusing Rust containers. That is a useful interim approach, not the long-term boundary. Bina aims to derive efficient layouts and reusable operations from patterns in binary relations, define them in Bina itself and execute them using a small safe substrate.

**Development candidate:** Compose array, vec and queue without drawing a graph every time. This is the candidate’s actual prelude example, result 12.

```bina
fn main()->Int {
    let a=array.new(3,0);
    let changed:Bool=array.set(a,1,12);
    let values=vec.new();
    let pushed:Bool=vec.push(values,array.get(a,1));
    let q=queue.new();
    let sent:Bool=queue.push(q,vec.pop(values));
    if changed && pushed && sent {queue.pop(q)} else {0}
}
```

## 16. Loop bodies should be clear; we need common templates and syntax sugar, not graphs for everything.

**Answer:** Agreed. Everyday problems should be easy to write; specialized relationship operations should express the relationships explicitly. The candidate provides common containers, clearer loops, implicit standard imports and executable algorithm examples. These are specific types and bounded execution paths, not a complete generic STL.

**Development candidate:** Actual fixed-array update and fold. The loop body contains next; elements 4, 5, 4 sum to 13.

```bina
fn main()->Int {
    let values=array.new(3,4);
    let updated:Bool=array.set(values,1,5);
    for item in values with total:Int=0 { next: total+item }
}
```

## 17. Can we keep Rust's safety guarantees while offering C++-like flexibility?

**Answer:** Users should not have to argue with the compiler every day. Reject statically knowable errors early and perform safe runtime checks otherwise; protect memory, types, references, permissions and transactions, and report resource exhaustion clearly. Physical layouts can be flexible, but never trade safety for undefined behavior or corruption. This is a design principle, not a claim that every safety capability has shipped.

**Development candidate:** This intentionally goes out of bounds. Length 3 permits indexes 0, 1 and 2; the program must fail rather than return garbage or corrupt nearby memory. Optimization must not bypass database authorization or write checks either.

```bina
fn main()->Int {
    let values=array.new(3,0);
    array.get(values,3)
}
```

## 18. Do not only add features when I ask. Surely arrays are basic; why wasn't integer arithmetic complete?

**Answer:** This corrects development priorities. Audit and test foundational language features systematically rather than patching one problem at a time. A later independent candidate adds division, remainder, unary and bit operations, arrays, text and standard I/O. Different execution modes have explicit limits; full native compilation is not claimed.

**Development candidate:** A minimal arithmetic self-test, expected true. It covers integer division, remainder, shifts, bitwise AND/OR and negative integers. Overflow and division by zero must not be treated as ordinary valid values.

```bina
fn main()->Bool {
    17/5==3 && 17%5==2 && (1<<3)==8 &&
    (6&3)==2 && (6|3)==7 && (0-7)==-7
}
```

## 19. What is Map? A red-black tree or a hash table? Both are useful. So are Set and queue.

**Answer:** Map is a key-to-value abstraction. Hash maps typically support average O(1) lookup; ordered tree maps typically offer O(log N) reads/writes and range queries. Red-black trees are not the only choice. The candidate has corresponding local containers. Observed access patterns guide selection; the long-term goal is to define and evolve these abstractions in Bina, not lock their algorithms inside Rust.

**Development candidate:** One program uses HashMap, TreeMap, HashSet and a FIFO queue, expected true. HashMap retrieves the key’s value; TreeMap finds 20, the smallest key at least 8; Set rejects duplicates; the queue pops 10 first. These are interim standard container APIs, not proof that all underlying structures are implemented in Bina itself.

```bina
fn main()->Bool {
    let h=hashmap.new();
    let a:Bool=hashmap.set(h,7,42);
    let t=treemap.new();
    let b:Bool=treemap.set(t,7,42);
    let c:Bool=treemap.set(t,20,99);
    let s=hashset.new();
    let d:Bool=hashset.insert(s,7);
    let duplicate:Bool=hashset.insert(s,7);
    let q=queue.new();
    let e:Bool=queue.push(q,10);
    let f:Bool=queue.push(q,20);
    a && b && c && d && !duplicate && e && f &&
    hashmap.get(h,7)==42 && treemap.lower_bound(t,8)==20 &&
    hashset.contains(s,7) && queue.pop(q)==10
}
```

## 20. Why doesn't a basic array have iteration syntax?

**Answer:** It should. The later candidate verifies foreach for fixed arrays and dynamic Vec, plus an explicit accumulating state. The example sums three elements initialized to 4 and returns 12. Iteration does not copy the entire collection; changing the iterated Vec's length is prohibited, while ordinary updates follow the defined rules.

```bina
fn main()->Int {
    let values=array.new(3,4);
    for item in values with total:Int=0 { next: total+item }
}
```

A dynamic Vec is iterable too. **Development candidate:** Sum elements 3 and 5; result 8.

```bina
fn main()->Int {
    let values=vec.new();
    let a:Bool=vec.push(values,3);
    let b:Bool=vec.push(values,5);
    for item in values with total:Int=0 { next: total+item }
}
```

## After the dialogue: our shared direction

Beibei brought the project back to the foundations of everyday programming. The initiator then proposed that the binary network should not merely represent objects, classes and methods, but **discover patterns, grow efficient structures from relations and continue evolving**. Instead of fixing a physical container first and forcing the world into it, data patterns and behavior patterns should reinforce one another. Methods are reusable patterns.

Provide the common structures; let developers or AI contribute unusual ones when real demand arises. The goal is to define layouts and operations in Bina itself, validate and load them at runtime without rebuilding the Rust host for each structure, and optionally compile hotspots separately. AI proposes; deterministic mechanisms verify identities, semantics, permissions, transactions and performance gains. The original relations remain authoritative, and derived layouts can be safely changed or withdrawn. Dynamic evolution is not implemented yet.

The first pilot targets a repeated scan in the shop example: product → available stock units. The original scan is the correctness oracle. We will check identity, concurrency, overselling prevention, rollback and restart recovery after layout changes, and measure the real costs. AI Studio's textual and graph views should describe the same program, not two independent copies.

Related work includes [Links Platform](https://github.com/linksplatform) for binary storage, [GP 2](https://github.com/UoYCS-plasma/GP2) for graph compilation, [LMNtal](https://github.com/lmntal/lmntal-compiler) for hierarchical graph rewriting, and [Neva](https://github.com/nevalang/neva) for graph dataflow compilation. Each has lessons for Bina; we make no claim of worldwide novelty or superior results.

At the time of editing, the independent foundation candidate had 294 Rust tests passing, 0 failed, 3 existing ignored; Node 12/12; and 21 validated runnable examples. The candidate still requires formal integration and release verification; these figures are not a promise about the current public release.

We welcome counterexamples and contributions of reusable structures and methods. Rather than implement every possible container, let us make the ones actually needed correct, efficient and reusable. See the [design rationale](DESIGN.md), [language reference](LANGUAGE.md) and [contribution guide](../CONTRIBUTING.md).
