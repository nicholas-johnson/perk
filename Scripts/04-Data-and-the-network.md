# Data and the network

## 19 · Follow the name

Let's trace the word Alice backwards from the top of a Perk page.

The heading reads a field called display name. That field belongs to a view. A view, here, is just the shape of the information a Rust function has agreed to give the page.

The function is called a resolver. And one of the first things the account resolver does is ask the request context for the signed-in user.

Why go to all that trouble? Why don't we have the browser send us the ID of the account it wants?

Well, I'm quite happy for you to tell me you'd like page two of your activity. I'm considerably less keen to accept your word for it that you're Alice.

So the resolver gets the identity from the session, uses that identity to look up the record and turns the result into the view.

In the demo there's a pretend accounts service behind that call. It even has a delay built in, so you can see what it costs to go and ask. You could replace that part with a real service. The heading would still be reading display name.

That's a useful point to put a boundary. The person designing the page gets to ask, “What do I know about the current account?” The person looking after the service can change how we find out.

## 20 · The email address that went missing

There's an email address in the Rust account view in Perk's demo. Go looking for it in the data sent to the web page and you won't find it.

That's deliberate. And the interesting bit is how it goes missing.

Think about three sets of information.

First, everything the accounts service knows about Alice. Then, the much smaller thing the resolver returns. In this case, a display name and an email address.

Finally, what does the page actually read?

The greeting reads the display name. The editor needs the display name. Cancel needs to know what to put back. Nobody's using the email.

Perk can follow those field reads and leave the email out of the page data. When the editor starts, the bit of data handed over with the HTML has the name it needs.

Now here's the code review I'd really pay attention to. Somebody changes a piece of code that read one field so it now takes the whole object. Perk can end up sending the whole view. Or somebody adds a little email label in a shared layout and suddenly the page does read the email.

So keep the view appropriate for the person who's allowed to receive it. Enforce that in Rust.

The compiler can see what you used. It can't decide what Alice was entitled to know.

## 21 · Two packets of information people mix up

If you've been looking at a Perk page and thinking, “Hang on, why is there JSON inside the HTML and also a URL where I can get JSON?” here's the distinction.

The little parcel inside the page is for getting started. We call it the handoff.

Suppose the heading says “Hello, Alice” and it's only ever going to sit there. The browser already has the letters. There's no particular reason to give it a second copy of that name just to display the heading.

Now add an editor that opens later and needs to fill in a field. That's a reason for the browser to have the name as data. It can come across in the handoff, ready for that first click.

The URL alongside the page has a different job. It's a way to ask the server for data. You'll see it ending in double underscore data dot JSON. It can return the fields the page uses, including fields that only went into the initial HTML.

When I open recent activity, the request can specify just activity. Rust runs that resolver with the session on the request.

So if you're trying to find out what information a page makes available, look in both places. Checking the little bit of JSON inside the document only answers half the question.

## 22 · Half a second, four ways

Perk has a lovely experiment in the streaming example. Somebody's opened a book, added a bookmark and saved a note. Getting those three bits of activity takes half a second, because the example deliberately makes you wait.

Where would you like to put that half second?

First option. Wait on the server. Send the page with the list already in it. Very straightforward. The heading waits too.

Second option. Send the heading. Have the browser come back for the list. Now you can see what page you're on while the request is in flight. We're using JavaScript and making a separate request.

Third option. Start sending the HTML, get as far as the list and leave the connection open. When the list is ready, carry on writing HTML. That's ordered streaming. You can get the heading early, and the list can arrive without a browser script. The footer behind it has to wait its turn.

Fourth option. Suppose you've got several sections and one takes eighty milliseconds. You'd quite like to see that one while the slow one is still thinking. Parallel streaming gives those sections places in the page and uses browser code to put the results in place as they're ready.

Same book. Same bookmark. Same half second.

Which version would I choose? Tell me whether the reader came here for the list or whether it's a sidebar next to the chapter they're trying to read.

## 23 · The decision you can't take back

There's a slightly terrifying moment in streaming a web page. It's the moment you start sending it.

Until then, you can change your mind. If the visitor's signed out, send them to the login page. If the article doesn't exist, send a four oh four.

Once you've sent the status and started sending the body, you can't call the first few bytes back and have another go.

That's why it's worth looking at the protected streaming example in Perk. There's an access check that runs as a server load, before the slow activity gets streamed.

It looks a bit peculiar in the template. There's a data source with nothing to display inside it. What did we load it for?

For the right to carry on.

And then there's a separate decision for a late failure. If activity is unavailable after we've started the page, there's a piece of fallback content we can show where the list would have gone.

So when you're designing a streamed page, draw a line across a piece of paper. Above the line, write everything that could change whether we ought to send this page at all. Below it, write the things we can live without.

That's a pretty good first pass at the architecture.

## 24 · Save and Cancel are different kinds of verbs

In the Perk account demo, Cancel does two little things. Put the original name back in the draft. Close the editor.

You need both. Just close the editor and the next time Alice opens it, there's that ridiculous name she typed in to see how long the field was.

Save is a much bigger commitment. We're asking a different machine to remember something.

The form posts to a Rust action. The framework checks the request and the form token. The application checks the user and the proposed name. On success, the action can send the browser back to the account page, where the greeting comes from the saved record.

Now do a slightly meaner test. Open the separate profile page in the demo, type Alice Smith and make the save request fail.

There's a browser test that does precisely this. It makes the action return a five oh three, then goes looking for Alice Smith in the input.

I love the fact that the test cares about those eleven characters.

The server couldn't keep its end of the bargain. The least the page can do is let Alice keep the work she's just done.
