# What the numbers mean

## 32 · Guess the weight of a login page

I ran Perk routes against the account demo. Let me give you three lines from the report.

The article. Zero bytes of JavaScript.

The login page. Also zero.

The account page. Twelve thousand five hundred and seventy-six bytes of JavaScript, with a gzip estimate of just over five thousand three hundred bytes.

Those are the figures from this particular build. There's no promise that your application will come out at five K. But look at what we can learn from those first two zeroes.

One of those routes is static. We could have built that article yesterday. The other is served on request and gives you a way to sign in. Completely different jobs on the server. Exactly the same amount of page JavaScript.

And that bigger number breaks down. There's code for the account page itself, there's shared runtime code and there's a loader for getting data in the browser.

These are cold visit figures. They don't tell you how much of that code somebody already has cached. They certainly don't include the photograph you just put at the top of the page.

What they give you is an excellent question for a pull request. Yesterday the login page said zero. Today it doesn't. What did we add?

## 33 · Rust can't make the other computer hurry up

Suppose it takes a quarter of a second to get a price back from a supplier. And suppose it takes one millisecond to turn the answer into HTML.

Now I come along with an absolutely miraculous piece of engineering. I've made the HTML part instantaneous.

How long are we waiting?

A quarter of a second.

I like Rust for this job. I like having a compiled function I can call to produce a page. I also like the fact that Perk can send a Server Timing header that separates time spent getting the data from time spent rendering it.

Open the network tools, pick the document and look at those timings. If most of the time is in sources, we can go and look at the supplier. Are we asking twice? Are we fetching information nobody reads? Can the customer start doing something useful before that price is available?

If rendering is expensive, great, we've learnt something different. Let's look at how many rows we've decided to print and what we're doing for each row.

A fast renderer matters when you're paying for that millisecond a million times. The customer waiting for one price and the engineer paying for a million pages have two perfectly good reasons to care about different numbers.

## 34 · Ask both questions now

Imagine you're in a restaurant. You ask the waiter for a glass of water. They go away, get the water, come back. Only then do you mention that you'd also quite like a menu.

There's an extraordinary amount of software that orders dinner like that.

In Perk, say a page has two independent server loads. One gets a list of products. The other gets the shop's opening hours. Perk can start those reads together.

If one takes a hundred milliseconds and the other takes two hundred, in a simple case you're waiting something closer to two hundred than three hundred. That's an illustration, assuming they really can proceed together.

There's another saving. If both the heading and the footer use the same server source, we can read it once for that request and use the answer twice.

But give two different resolvers different names and have them both call the same service behind the scenes, and you can still end up doing the work twice. The compiler doesn't know what's happening inside your service.

And if I need the result of the first call to work out what to ask in the second, well, now I've got a real dependency.

You can have the water and the menu together. You probably want to see the menu before you order the soup.

## 35 · The bug between two correct programs

Perk had a bug involving infinity. Which sounds much grander than it was.

A Rust function could return a floating point value like infinity, or that peculiar value called “not a number.” The Rust renderer could put a representation of it on the page.

Then we needed to give the same data to the browser.

How do we send it? JSON.

How do you write infinity as a number in JSON?

You can't.

In this path, what arrived on the other side was null. So now the two versions of the page could disagree, even though they'd started with the same result from the same function.

Perk has tests that take the real browser rendering code, run it in Node and compare the output with what Rust produced. That comparison caught the discrepancy. For those non-finite fields coming from the server, Rust now treats them as null too. There's a little test page that keeps the case around.

What I find interesting is where you'd have had to look to spot it. You could spend all day reading the Rust function. You could spend all day reading the JavaScript. The important thing happened on the journey between them.

Sometimes the third programming language in your application is the format the first two use to talk.

## 36 · Why can't I just call a function?

Here's something about Perk that might annoy you on your first afternoon.

You've got a lovely JavaScript function that formats a date. You put it in braces in a heading. The compiler complains.

And you think, “Hang on, I've just written a JavaScript function in a click handler and you were perfectly happy with that.”

Fair question.

When you click, we know there's a browser there to run the code. When we're making the first version of the heading, there might be a Rust process building a website on a machine that has never met you.

Which time zone should it use? Which language? If it's just after midnight in one place and just before midnight in another, which day was yesterday?

Perk keeps the shared expression language small. You can read fields, do arithmetic, compare values, choose between alternatives. For a formatted date that belongs in the original heading, one answer is to make the formatting decision in the Rust resolver and return the label.

If the whole point is to show the time in the visitor's own time zone, that's useful information too. Now you know there's a job for the browser.

That compiler error has just made you decide whose Tuesday it is.

## 37 · When I'd hesitate

Would I use Perk for everything? No. Here's the project that would make me sit down and do a little experiment first.

Imagine an audio editing tool in a browser. There's a huge timeline, keyboard shortcuts, drag selection, a pile of existing JavaScript libraries and people who want to carry on working on a train with no signal.

Most of the difficult work in that product starts after the page arrives.

I can see a lovely role for Perk in the public site, the account area and the project list. For the editor itself, I'd take the hardest interaction, build a thin version of it and see what happens. Who owns the elements on screen? What happens when we leave and come back? How much work are we doing every time the pointer moves?

And I'd look at the team. If nobody wants to own a Rust service, that's a real cost. The compiler has rules to learn. A familiar-looking template can still have unfamiliar limits.

For a publishing site with accounts, forms, lists and little bits of rich interaction, I can point to where Perk earns its keep almost immediately.

Choose the awkwardest five minutes of your product and prototype those. Every framework can do your About page.
