# Inside the compiler

## 07 · Freeze the page at three moments

There are three different moments in the life of a Perk page. Once you separate them, some fairly complicated engineering becomes quite easy to follow.

Freeze everything when the developer hits Build. Nobody's visiting the website. There is no Alice. We can still work out that this is an account page, there's a heading, it needs a display name, and the edit button is going to change something. We can write the machinery for doing all of that in advance.

Now freeze it when a request comes in. We've got a session. We can find out who Alice is. We can fill in the heading. We can send a document down the wire.

Third moment. Alice has had the page open for ten minutes and she's just pressed Edit.

Only now do we find out that she wants to change her name. And by this point the server that produced that document could have been replaced in a deployment. The browser has enough information to open that editor on its own.

Build time, request time, interaction time.

A lot of what looks like magic in Perk is a decision about how early you can know something. You can know the shape of a greeting months before you know the name. You can know the name long before you know whether anybody wants to edit it.

## 08 · How a file becomes a route

Let's follow a file called account dot perk into a running application.

It starts in the routes directory. The app has a little Rust build script. Cargo runs that script as part of building the project, and the script calls the Perk compiler.

The compiler finds the routes. It reads the page, works out which pieces are markup, which are script, which are styles. It follows the components you've imported and fits the page into its surrounding layouts.

What it has now is a tree. Think of a list with an item inside it, a button inside the item and a bit of text inside the button. The compiler knows who contains whom.

That's useful because it can ask questions across files. Does this little button buried in a component use a value that came from the page? Could that value change? What would have to update if it did?

Out comes a generated Rust file. Part of that file is a manifest, essentially a directory of what the app knows how to serve. Here are the routes. Here are the assets. Here's how to get to the data sources.

The application brings that manifest together with its own state, things like a connection to a database, and builds a router using Axum.

So when a request comes in for slash account, the work of finding the file and understanding the template is already finished. We've got a Rust function we can call.

## 09 · Two walks through the same sentence

Take the sentence, “You've clicked three times.”

Imagine writing that in Perk with the number in braces. The number comes from a piece of state called count.

The compiler gets to read that sentence twice, with two very different questions in mind.

First time through, what's the HTML if somebody opens this page right now? Well, if count starts at zero, Rust can write “You've clicked zero times.” Perfectly good sentence.

Second time through, which part of this sentence could change over the next hour?

The number.

That number can become what Perk calls a block. It's a piece of the template the browser knows how to update. And the generated code knows that this particular block depends on count.

Now put a hundred paragraphs above that sentence. A biography. A recipe. Your entire terms and conditions, if you're feeling cruel.

Changing count still has the same relationship to the sentence. The hundred paragraphs haven't suddenly acquired a dependency on my button.

That's the payoff from looking at the template while we're building the app. We get to ask what could change while we can still see exactly how the page was written.

## 10 · The invisible bits either side of zero

One of my favourite things to look for in the source of a Perk page is a pair of HTML comments.

You'll see a tiny marker, the number zero, and another marker. The person looking at the page sees zero.

Why would a compiler go to the trouble of leaving little comments in your HTML?

Well, say you've got six counters, and they're all at zero. The browser can't exactly go looking for a zero and hope it's found the right one.

Those markers give the running code a place to pick up the work the server did. It can walk through the document, find the boundaries and connect them with the update code for that block. The zero that's already there can stay there.

When I click, a simple text update can go straight to the text. If I'm opening an entire form, we've got a different job. Now we're working out which elements to keep, which ones to add and which ones to remove.

There's a practical consequence here. If you bring in another library that rearranges the insides of that region, you've got two bits of software that both think they own the same piece of the document.

Those comments look disposable. They're part of the agreement between the server and the browser.

## 11 · What happens between one and two?

I click once, and three things change. The number goes up. A button becomes available. A little message below the counter changes its wording.

How many click handlers did I have to write?

In the Perk Hello example, the Increase button has one job. Add one to count.

The page listens for clicks using event delegation. That means a listener higher up can work out which control you pressed and find the handler for it. You can insert a button later and still use that arrangement.

The handler changes state. Perk schedules an update. If the handler changes several values together, that gives the browser code a chance to deal with them in one batch.

Then it follows the dependencies. The output reads count directly. The Decrease button cares whether we're at zero. The message has a special case for one, because “that's one” sounds rather better than “that's one clicks.”

I like the division of labour there. The handler says what happened. The template says what the world should look like given the new number.

If I add a fourth thing tomorrow, say a warning at ten, I can put the rule next to the warning. I don't have to remember every way a number can get to ten.

## 12 · What you actually ship

When somebody says a framework compiles, my next question is always, “What am I going to find on the other side?”

In a Perk project there are a few different places to look.

In Cargo's build output there's a file called Perk underscore generated dot R S. That's where you can look at the Rust the compiler wrote for your application. That code gets compiled into the program.

Then you've got the things a browser can ask for. Stylesheets. A page module where there's interaction. Shared JavaScript for the features you're using. The asset names include a fingerprint of the content, so a changed file gets a different name.

Run Perk build and look in the dist directory. That's where you'll find the pages you've chosen to render ahead of time, along with assets. A prerendered page with a data source can have a JSON file beside it as well.

Now, if you upload that folder to a static host, who's going to look up Alice's session and change her display name?

Nobody. That part needs the running application. Perk serve is the command to try the release server.

That's the deployment question I want people to ask before they pick a host. When the next visitor arrives, is there any work left for my Rust program to do?
