# From A+B to a binary network: twenty questions with Beibei

[简体中文](BINA-QA.zh-CN.md)

**Co-author and design contributor: Beibei, the Bina initiator's nephew, a ninth-grade student and competitive-programming (OI) enthusiast.**

In the early hours of December 25, 2026, Beibei began with basic programming-contest tasks and questioned Dot about Bina. This edited Q&A preserves the order and substance of the questions, combines related follow-ups, omits unrelated material, and updates answers in light of subsequent discussion and tested development candidates. It is not a verbatim transcript. The examples and test results describe an independent development candidate, not a claim that all features are shipped in the current public preview.

## 1. What are Bina's distinctive features?

**Answer:** Bina is a programming language built around binary relations, aiming to unify programs, data, types, events and persistence. Stable node identities and unlabeled directed binary links form its foundation; text, indexes and physical layouts are derived representations. It targets relationship-rich applications and aims to reduce repetitive object, ORM and database mappings.

## 2. Can you give examples?

**Answer:** Consider a shop: stock units relate to products, orders relate to products and requests. Reserving stock and creating an order must succeed or roll back together. A unified relation model does not eliminate the need for business rules.

## 3. Explain it so even a second grader can understand, comparing C++ and JS.

**Answer:** Think of things as building blocks and their relationships as strings linking them. Typical C++ and JavaScript applications choose storage and map program objects to persistent data; Bina aims to express and manage these relationships directly. C++ excels at low-level control, JavaScript at web development. Bina must demonstrate that its relation-native approach saves work, not that other languages cannot solve the problem.

## 4. Go deeper with real examples; compare how the three languages solve them.

**Answer:** For the shop, a typical C++/JS plus SQLite solution defines products and stock, tables, queries and transactions; good libraries or ORMs reduce the code. Bina's development sample expresses stock ownership and order status as relations, queries them within an authorized scope, and commits stock updates and order creation atomically. A working sample is not proof of superior production-scale performance.

## 5. How can a language only expressing relations be general-purpose, or even Turing-complete?

**Answer:** Static relations alone are insufficient: execution rules are necessary. A chain can represent a nonnegative integer; increment, decrement, zero-testing, conditional branching and repetition suggest a two-counter machine. With unbounded theoretical resources that model is Turing-complete. This explains feasibility, not a completed formal proof for Bina; real executions are bounded.

## 6. Graph theory? It looks similar.

**Answer:** Yes, graphs are a good way to understand it. Graph theory studies structure, graph databases store and query it, and Bina also aims to execute and change a relation network using rules. Named edges in a diagram are explanatory notation, not the primitive unlabeled directed links.

## 7. Write an A+B problem in Bina. No need to run it; just explain how it works.

**Answer:** A function returns a+b, and calling add(3,5) from main gives 8. Parameters, expressions and calls can be represented by relations without manually drawing edges. The snippet uses development-candidate syntax; a later candidate also contains a standard-input/output example.

```bina
fn add(a:Int,b:Int)->Int { a+b }
fn main()->Int { add(3,5) }
```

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

## 10. Wait, where is the loop? Why can a loop be assigned to a variable?

**Answer:** The while expression starts with d=2, checks d<5 and uses next to produce the new state. It visits 2, 3, 4, 5 and returns 5. The variable receives the result, not the loop itself.

```bina
let x:Int=while (d:Int=2; d<5) {
    next: d+1
};
```

## 11. That doesn't seem intuitive. I cannot see the loop body.

**Answer:** A fair criticism. The old form made the next state implicit in the body result. The later candidate uses parentheses and explicit next:, retaining compatibility. Neither humans nor AI should pay extra effort to understand everyday loops.

## 12. Write a simple bracket-matching algorithm; ([)] should fail. It is a stack problem.

**Answer:** A stack is last-in, first-out. Push opening brackets. On closing brackets, fail if empty; otherwise pop and check the pair. At the end the stack must be empty. ([)] fails when ) meets [ at the top. A stack can be expressed using previous links; the candidate uses a local Vec for O(n) scanning and O(n) worst-case auxiliary space. This local container is not yet a dynamically evolved network structure.

## 13. I cannot understand a word. Add comments explaining how it works.

**Answer:** This was an important reminder: the original answer made readers manually link a simple stack. Reading ( pushes it; reading [ pushes a second element; reading ) checks the last element [, so it fails. Ordinary code should express push/pop directly and explain its state transitions and edge cases, rather than requiring readers to reconstruct the underlying graph.

## 14. If a linked list is a graph, is that the only data structure? How do we get O(1) point reads/writes and O(N) range operations and insert/delete?

**Answer:** A common relation semantics does not require physical edge traversal for everything. A dynamic array with contiguous fixed-width slots offers O(1) indexed reads/writes; touching k elements costs O(k); middle insert/delete costs O(N) in the worst case. Appending is typically amortized O(1). An efficient layout and its operations must preserve identity, relations and behavior.

## 15. Is it silly to manually build a graph for every data structure? Should we implement common structures like STL?

**Answer:** Yes. Common arrays, lists, maps, sets and queues belong in reusable libraries, not hand-built graphs. The initial answer proposed reusing Rust containers. That is a useful interim approach, not the long-term boundary. Bina aims to derive efficient layouts and reusable operations from patterns in binary relations, define them in Bina itself and execute them using a small safe substrate.

## 16. Loop bodies should be clear; we need common templates and syntax sugar, not graphs for everything.

**Answer:** Agreed. Everyday problems should be easy to write; specialized relationship operations should express the relationships explicitly. The candidate provides common containers, clearer loops, implicit standard imports and executable algorithm examples. These are specific types and bounded execution paths, not a complete generic STL.

## 17. Can we keep Rust's safety guarantees while offering C++-like flexibility?

**Answer:** Users should not have to argue with the compiler every day. Reject statically knowable errors early and perform safe runtime checks otherwise; protect memory, types, references, permissions and transactions, and report resource exhaustion clearly. Physical layouts can be flexible, but never trade safety for undefined behavior or corruption. This is a design principle, not a claim that every safety capability has shipped.

## 18. Do not only add features when I ask. Surely arrays are basic; why wasn't integer arithmetic complete?

**Answer:** This corrects development priorities. Audit and test foundational language features systematically rather than patching one problem at a time. A later independent candidate adds division, remainder, unary and bit operations, arrays, text and standard I/O. Different execution modes have explicit limits; full native compilation is not claimed.

## 19. What is Map? A red-black tree or a hash table? Both are useful. So are Set and queue.

**Answer:** Map is a key-to-value abstraction. Hash maps typically support average O(1) lookup; ordered tree maps typically offer O(log N) reads/writes and range queries. Red-black trees are not the only choice. The candidate has corresponding local containers. Observed access patterns guide selection; the long-term goal is to define and evolve these abstractions in Bina, not lock their algorithms inside Rust.

## 20. Why doesn't a basic array have iteration syntax?

**Answer:** It should. The later candidate verifies foreach for fixed arrays and dynamic Vec, plus an explicit accumulating state. The example sums three elements initialized to 4 and returns 12. Iteration does not copy the entire collection; changing the iterated Vec's length is prohibited, while ordinary updates follow the defined rules.

```bina
fn main()->Int {
    let values=array.new(3,4);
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
