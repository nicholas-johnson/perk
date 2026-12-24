# What Perk means

## 38 · A website should be generous to strangers

Think about the most casual relationship you can have with a website.

Somebody sends you a link. You tap it because you want to know what time the swimming pool closes. You're standing in a car park. It's raining. You've got a child in a swimming costume.

You have absolutely no intention of becoming a user of the leisure centre's digital experience.

You want to see the number six.

I think the web is at its best when it's incredibly generous to that person. Here's a link. Here's an answer. You can read it, send it to somebody else, go away and get on with your life.

That's part of the appeal of Perk for me. There's room in the same application for the person who runs the leisure centre and spends eight hours a day in the booking system, and the person standing in the rain.

Give the staff member keyboard shortcuts. Give them a calendar that updates as they move things around. Spend a considerable amount of engineering time making their day easier.

And let me put the opening hours in the first handful of HTML the parent receives.

Both of those people are customers. Only one of them came here to use software.

## 39 · The value of a link

Here's a tiny detail in the Perk to-do example that I'd happily spend an entire design meeting discussing.

Click the filter for completed tasks. Look at the address. There's a little question mark, then show equals done.

That choice has consequences. I can refresh. I can bookmark that view. I can go Back. And if I copy the address into a different browser, I'm taking the idea of “show me completed tasks” with me. The tasks themselves belong to the session.

Now imagine we put absolutely everything in the address. The sentence I'm halfway through typing. The contents of a private note. Terrible idea.

Or imagine we keep absolutely everything in a JavaScript variable. Now I can't even give you a link to page three of the search results.

So when somebody says, “Where should I put my state?” I like to ask them to imagine copying the URL into a message.

What would you expect the other person to see? What would you be horrified if they saw? What would you like to find if you opened it yourself next Thursday?

The web has several different kinds of memory. A link is the one you can give to somebody else.

## 40 · Sharing a product across screens

What should a website and a phone app have in common?

For a start, I'd quite like them to agree about my name.

Perk lets you put a file called account dot native dot perk alongside account dot perk. Same public route, two views. The web version can use headings and forms. The phone screen can use a stack, a text field and a native button.

The phone screen has a more restricted language. The compiler checks it and produces a description of the widgets and state. On iOS there's SwiftUI. On Android there's Jetpack Compose. You write that portable screen once for the two phone platforms.

Now follow the Save button. In the account example it goes back to the same profile action. The account information comes from the same Rust resolver. Each view can ask for the fields it actually shows.

Look closely and you'll even see different editing decisions. On the web you press Edit to reveal the form. On the phone screen there's a field sitting there with the current name as a placeholder.

I think that's a rather nice definition of consistency. The interfaces can disagree about where to put your thumb. They really ought to agree about who you are and what happens when you press Save.

## 41 · Page forty-seven is a terrible bookmark

Say I'm reading a book on my phone. I'm on page forty-seven. I make the text twice as big.

Where am I now?

Forty-seven has become an absolutely useless piece of information. Half the words have moved.

There's a reader example in Perk called Field Notes. One of the things you can try is changing the type size, changing how the chapter is displayed, leaving it and coming back. The example can restore your place using the paragraph. There's even a book with missing paragraph identifiers so you can try the fallback to paragraph position.

That example also does something I find quite refreshing. On the phone you get native navigation and controls. And inside that, for the body of the chapter, there's an embedded HTML document.

We've spent a very long time teaching browsers how to lay out paragraphs. Seems a shame to waste it.

And buried in this apparently technical decision is a question about meaning. What was I really asking the software to remember? A number the layout engine came up with on Tuesday? Or the bit of the story where I fell asleep?

If you store the right thing, you can change almost everything around it and still take me back to where I was.

## 42 · What the original proposal got right

The thing I like about the original Perk design proposal is that you can disagree with it by running a test.

It starts out with a public article and a private account page. Then it makes some promises.

Build the article. Can I find a static file? Did any JavaScript come along for the ride?

Sign in. Can I find my name in the raw response? How many times did we have to ask the accounts service for it?

Open recent activity. Whose activity did I get? Try it again as somebody else. Try going straight to the data address as well.

Change the name through a form. Does the next page know about the change?

Those ideas made it into the acceptance tests in the account demo. You can open the file. There's a pretend upstream service with counters so you can ask how many times it was called. There are separate browser checks for what happens once the page is live.

That's a habit I'd steal for any software project. Take the grandest paragraph in your proposal and try to turn it into a handful of observations a stranger could make.

If we say the framework respects the reader's time, where would we look to find out whether we kept our word?

## 43 · A good abstraction leaves clues

There's a point in learning any framework when the lovely simple example stops working and you find out what sort of relationship you're going to have with the thing.

Can I follow it down a level?

In Perk I can start with a template in the documentation. For a compiled sample I can look at the generated Rust and JavaScript underneath. If I change something in my own project, I can look at the route report. I can open the original response. I can find the comment markers. I can watch a request go out for activity and read what comes back.

Even the documentation has a stake in this. The site build runs the Perk compiler over the Perk examples. If a sample stops compiling, the build can fail.

That doesn't prove every example is good advice. But it does give the manual and the tool a regular opportunity to disagree in private, before they embarrass one another in front of a beginner.

And this matters even more when an agent wrote the first version of your page. You might be meeting your own code for the first time during review.

I want the short route to a working page. I also want a route from the working page back to an explanation.

## 44 · What I'd like to disappear

There's quite a lot of machinery behind a Perk page. A parser. A compiler. A way of representing values so two languages can agree. A router. A browser runtime. A test runner. And that's before you get anywhere near a phone.

So there's a fair question. If you care so much about simplicity, why have you got all this stuff?

Because I think it matters who has to deal with the complexity, and how often.

If a compiler author works out once how to spot which bits of a page depend on a counter, every person writing a counter can benefit. If the work happens when we build the site, we can keep some of it off the visitor's phone altogether.

The danger is that we make the compiler so clever nobody can explain the result. That's why I keep coming back to the output.

Can I open the file? Can I tell you where the name came from? Can I tell you why we made that request? Can I show you what happens if it fails?

And then, once we've answered all those questions, can we get the whole lot out of the way?

Because Alice has been trying to change her surname for the best part of an hour now, and I think we ought to let her.
